//! GUI controller: owns the device list and engine, feeds the Slint window
//! (`ui/app.slint`) and reacts to its callbacks. Everything here runs on the UI
//! thread; device scans and test tones run on worker threads and report back
//! through channels that the 30 fps tick drains.
//!
//! There is no Start button: mirroring runs whenever at least one other device
//! is switched on, unless the user pressed Pause (`paused`, remembered).

pub mod platform;
pub mod store;
pub mod update;

slint::include_modules!();

use crate::backend::{Backend, VolumeControl};
use crate::devices::{DeviceInfo, DeviceKind, display_name};
use crate::engine::{Engine, MAX_VOLUME, OutputSettings, SinkState, play_test_tone};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use store::{SavedOutput, Store};

const SCAN_EVERY: Duration = Duration::from_secs(2);
const FLASH_FOR: Duration = Duration::from_secs(4);
const UPDATE_EVERY_SECS: u64 = 24 * 60 * 60;
const SYSTEM_SYNC_TICKS: u64 = 15; // ~0.5 s

struct Device {
    info: DeviceInfo,
    settings: Arc<OutputSettings>,
    /// Mirrored device: mirror on/off. Source: not muted.
    on: bool,
    vol: Option<Box<dyn VolumeControl>>,
    os_volume: i32,
    /// We muted the source; unmute it on exit.
    muted_by_app: bool,
}

pub struct Controller {
    backend: Arc<dyn Backend>,
    engine: Arc<Engine>,
    ui: slint::Weak<AppWindow>,
    pub store: Store,
    devices: Vec<Device>,
    rows: Rc<VecModel<RowData>>,
    flash: Option<(String, bool, Instant)>,
    tip_dismissed: bool,
    /// Shown below the list whenever there is no newer message.
    update_notice: String,
    update_rx: Option<Receiver<update::Outcome>>,
    /// The OS title bar has our colours (retried each tick until the window exists).
    title_styled: bool,
    ticks: u64,
    scan_rx: Option<Receiver<Result<Vec<DeviceInfo>, String>>>,
    scan_now: Option<Sender<()>>,
    test_tx: Sender<Vec<(String, Option<String>)>>,
    test_rx: Receiver<Vec<(String, Option<String>)>>,
}

impl Controller {
    pub fn new(backend: Arc<dyn Backend>, ui: &AppWindow, store: Store) -> Rc<RefCell<Self>> {
        let rows = Rc::new(VecModel::default());
        ui.set_rows(ModelRc::from(rows.clone()));
        ui.set_font_family(platform::font_family().into());
        let dark = match store.data.theme.as_deref() {
            Some("light") => false,
            Some("dark") => true,
            _ => platform::system_prefers_dark(),
        };
        ui.global::<Theme>().set_dark(dark);
        let (test_tx, test_rx) = channel();
        let engine = Arc::new(Engine::new(backend.clone(), backend.engine_config()));
        let ctl = Rc::new(RefCell::new(Self {
            backend,
            engine,
            ui: ui.as_weak(),
            store,
            devices: Vec::new(),
            rows,
            flash: None,
            tip_dismissed: false,
            update_notice: String::new(),
            update_rx: None,
            title_styled: false,
            ticks: 0,
            scan_rx: None,
            scan_now: None,
            test_tx,
            test_rx,
        }));
        wire_callbacks(ui, &ctl);
        ctl
    }

    /// Scan devices every 2 s on a worker thread (the UI thread never blocks on audio).
    pub fn start_watcher(&mut self) {
        let (tx, rx) = channel();
        let (now_tx, now_rx) = channel::<()>();
        let backend = self.backend.clone();
        std::thread::Builder::new()
            .name("device-watcher".into())
            .spawn(move || {
                backend.thread_init();
                loop {
                    let r = backend.list_outputs().map_err(|e| format!("{e:#}"));
                    if tx.send(r).is_err() {
                        return;
                    }
                    match now_rx.recv_timeout(SCAN_EVERY) {
                        Ok(()) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                        Err(_) => return,
                    }
                }
            })
            .expect("spawn watcher");
        self.scan_rx = Some(rx);
        self.scan_now = Some(now_tx);
    }

    /// Once a day, let a copy without a package manager fetch the newest version. It is
    /// swapped in on disk; the running one carries on until it is closed.
    pub fn start_updater(&mut self) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let last = self.store.data.update_checked.unwrap_or(0);
        let due = last > now || now - last >= UPDATE_EVERY_SECS;
        if !due || self.store.data.auto_update == Some(false) || !update::self_updating() {
            return;
        }
        self.store.data.update_checked = Some(now);
        self.store.touch();
        let (tx, rx) = channel();
        self.update_rx = Some(rx);
        std::thread::spawn(move || match update::update() {
            Ok(outcome) => {
                let _ = tx.send(outcome);
            }
            // e.g. offline: not worth a message, it tries again tomorrow
            Err(e) => log::warn!("update check: {e:#}"),
        });
    }

    pub fn is_running(&self) -> bool {
        self.engine.is_running()
    }

    fn source(&self) -> Option<&Device> {
        self.devices.iter().find(|d| d.info.is_default)
    }

    fn find(&mut self, id: &str) -> Option<&mut Device> {
        self.devices.iter_mut().find(|d| d.info.id == id)
    }

    fn any_mirror_on(&self) -> bool {
        self.devices.iter().any(|d| d.on && !d.info.is_default)
    }

    // ------------------------------------------------------------------ devices

    pub fn apply_devices(&mut self, mut list: Vec<DeviceInfo>) {
        list.sort_by(|a, b| {
            (!a.is_default, a.kind.rank(), a.name.to_lowercase()).cmp(&(
                !b.is_default,
                b.kind.rank(),
                b.name.to_lowercase(),
            ))
        });
        let same = list.len() == self.devices.len()
            && list.iter().zip(&self.devices).all(|(a, b)| {
                a.id == b.info.id && a.name == b.info.name && a.is_default == b.info.is_default && a.kind == b.info.kind
            });
        if same {
            return;
        }
        let old_source = self.source().map(|d| d.info.id.clone());
        let mut old: Vec<Device> = std::mem::take(&mut self.devices);
        for info in list {
            let dev = match old.iter().position(|d| d.info.id == info.id) {
                Some(i) => {
                    let mut d = old.swap_remove(i);
                    if d.info.is_default != info.is_default {
                        // role changed: source <-> mirror
                        if info.is_default {
                            d.on = d.vol.as_mut().is_none_or(|v| !v.muted().unwrap_or(false));
                        } else {
                            if d.muted_by_app {
                                if let Some(v) = d.vol.as_mut() {
                                    let _ = v.set_muted(false);
                                }
                                d.muted_by_app = false;
                            }
                            d.on = self.store.output(&info.id).enabled;
                        }
                    }
                    d.info = info;
                    d
                }
                None => self.new_device(info),
            };
            self.devices.push(dev);
        }
        for mut gone in old {
            if gone.muted_by_app
                && let Some(v) = gone.vol.as_mut()
            {
                let _ = v.set_muted(false);
            }
        }
        let new_source = self
            .source()
            .map(|d| (d.info.id.clone(), d.info.name.clone(), d.info.kind));
        if let Some((id, name, kind)) = &new_source {
            if old_source.is_some() && old_source.as_deref() != Some(id.as_str()) {
                self.flash(format!("Now playing from {}", display_name(name, *kind).0), false);
            }
            self.engine.set_source(id);
        }
        self.sync_engine();
        self.refresh();
    }

    fn new_device(&mut self, info: DeviceInfo) -> Device {
        let saved = self.store.output(&info.id);
        let settings = OutputSettings::new(saved.volume, saved.delay_ms);
        let mut vol = self.backend.volume_control(&info.id);
        let mut os_volume = 100;
        let mut muted = false;
        if let Some(v) = vol.as_mut() {
            settings.set_volume(1.0); // loudness comes from the OS volume, not digital gain
            os_volume = (v.volume().unwrap_or(1.0) * 100.0).round() as i32;
            muted = v.muted().unwrap_or(false);
        }
        let on = if info.is_default { !muted } else { saved.enabled };
        Device {
            info,
            settings,
            on,
            vol,
            os_volume,
            muted_by_app: false,
        }
    }

    /// Match the engine to the switches: run while a mirror is on and not paused.
    fn sync_engine(&mut self) {
        let wanted = self
            .devices
            .iter()
            .filter(|d| d.on && !d.info.is_default)
            .map(|d| (d.info.clone(), d.settings.clone()))
            .collect();
        self.engine.sync_outputs(wanted);
        let source = self.source().map(|d| d.info.id.clone());
        let should_run = !self.store.data.paused && self.any_mirror_on() && source.is_some();
        match (should_run, self.engine.is_running()) {
            (true, false) => self.engine.start(source.as_deref().unwrap_or_default()),
            (false, true) => self.engine.stop(),
            _ => {}
        }
    }

    fn remember(&mut self, id: &str) {
        let Some(d) = self.devices.iter().find(|d| d.info.id == id) else {
            return;
        };
        if d.info.is_default {
            return; // the source's on/off is the OS mute; nothing to remember
        }
        let out = SavedOutput {
            enabled: d.on,
            volume: d.settings.volume(),
            delay_ms: d.settings.delay_ms(),
        };
        self.store.set_output(id, out);
    }

    /// Pick up volume / mute changed elsewhere (volume keys, OS mixer, earbud buttons).
    fn sync_from_system(&mut self) {
        for d in &mut self.devices {
            let Some(v) = d.vol.as_mut() else { continue };
            let (Ok(vol), Ok(muted)) = (v.volume(), v.muted()) else {
                continue;
            };
            d.os_volume = (vol * 100.0).round() as i32;
            if d.info.is_default && d.on == muted {
                d.on = !muted;
                d.muted_by_app = false; // changed outside the app: leave it as the user set it
            }
        }
    }

    // ------------------------------------------------------------------ actions

    pub fn on_toggled(&mut self, id: &str, on: bool) {
        let Some(d) = self.find(id) else { return };
        if d.info.is_default {
            if let Some(v) = d.vol.as_mut()
                && v.set_muted(!on).is_ok()
            {
                d.on = on;
                d.muted_by_app = !on;
            }
        } else {
            d.on = on;
            if on && self.store.data.paused {
                // switching a device on is a clear "play": lift a pause
                self.store.data.paused = false;
                self.store.touch();
            }
        }
        self.remember(id);
        self.sync_engine();
        self.refresh();
    }

    pub fn on_volume(&mut self, id: &str, value: i32) {
        let Some(d) = self.find(id) else { return };
        match d.vol.as_mut() {
            Some(v) => {
                if v.set_volume(value as f32 / 100.0).is_ok() {
                    d.os_volume = value;
                }
            }
            None => d.settings.set_volume(value as f32 / 100.0),
        }
        self.remember(id);
        self.refresh();
    }

    pub fn on_delay(&mut self, id: &str, value: i32) {
        let Some(d) = self.find(id) else { return };
        d.settings.set_delay_ms(value.max(0) as u32);
        self.remember(id);
        self.refresh();
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.store.data.paused = paused;
        self.store.touch();
        self.sync_engine();
        self.refresh();
    }

    pub fn toggle_pause(&mut self) {
        let paused = !self.store.data.paused;
        self.set_paused(paused);
    }

    pub fn test(&mut self, id: &str) {
        let devices: Vec<DeviceInfo> = self
            .devices
            .iter()
            .filter(|d| d.info.id == id)
            .map(|d| d.info.clone())
            .collect();
        let (backend, tx) = (self.backend.clone(), self.test_tx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(play_test_tone(backend, &devices));
        });
    }

    pub fn rescan(&mut self) {
        if let Some(tx) = &self.scan_now {
            let _ = tx.send(());
        }
        self.flash("Looking for devices…".into(), false);
    }

    pub fn toggle_theme(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let theme = ui.global::<Theme>();
        let dark = !theme.get_dark();
        theme.set_dark(dark);
        self.store.data.theme = Some(if dark { "dark" } else { "light" }.into());
        self.store.touch();
        self.title_styled = false; // re-applied on the next tick
    }

    fn style_title_bar(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let theme = ui.global::<Theme>();
        self.title_styled = platform::style_title_bar(ui.window(), theme.get_dark(), theme.get_bg(), theme.get_text());
    }

    pub fn dismiss_tip(&mut self) {
        self.tip_dismissed = true;
        self.refresh();
    }

    fn flash(&mut self, text: String, error: bool) {
        self.flash = Some((text, error, Instant::now()));
    }

    /// Unmute what we muted, stop audio, save settings.
    pub fn shutdown(&mut self) {
        for d in &mut self.devices {
            if d.muted_by_app
                && let Some(v) = d.vol.as_mut()
            {
                let _ = v.set_muted(false);
            }
        }
        self.engine.stop();
        self.store.save();
    }

    // ------------------------------------------------------------------ tick

    pub fn tick(&mut self) {
        self.ticks += 1;
        if !self.title_styled {
            self.style_title_bar();
        }
        let scans: Vec<_> = self
            .scan_rx
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for scan in scans {
            match scan {
                Ok(list) => self.apply_devices(list),
                Err(e) => self.flash(format!("Device scan failed: {e}"), true),
            }
        }
        while let Ok(results) = self.test_rx.try_recv() {
            let failed: Vec<String> = results
                .iter()
                .filter_map(|(id, err)| {
                    let d = self.devices.iter().find(|d| &d.info.id == id)?;
                    let name = display_name(&d.info.name, d.info.kind).0;
                    err.as_ref().map(|e| format!("{name}: {e}"))
                })
                .collect();
            if !failed.is_empty() {
                self.flash(format!("Test sound failed on {}", failed.join("; ")), true);
            }
        }
        if let Some(outcome) = self.update_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.update_notice = outcome.notice().unwrap_or_default();
        }
        if self.ticks.is_multiple_of(SYSTEM_SYNC_TICKS) {
            self.sync_from_system();
        }
        if self.ticks.is_multiple_of(30) {
            self.store.save_if_dirty();
        }
        self.refresh();
    }

    // ------------------------------------------------------------------ view

    fn source_data(&self, d: &Device) -> SourceData {
        let (name, sub) = display_name(&d.info.name, d.info.kind);
        let l = self.engine.source_levels();
        SourceData {
            id: d.info.id.as_str().into(),
            name: name.into(),
            sub: sub.into(),
            icon: icon_for(d.info.kind).into(),
            muted: !d.on,
            can_mute: d.vol.is_some(),
            has_volume: d.vol.is_some(),
            volume: d.os_volume,
            level: l[0].max(l[1]).clamp(0.0, 1.0),
        }
    }

    fn row_data(&self, d: &Device, first: bool) -> RowData {
        let running = self.engine.is_running();
        let (name, sub) = display_name(&d.info.name, d.info.kind);
        let mut detail = String::new();
        let mut level = 0.0;
        let state = if !d.on {
            "off"
        } else if !running {
            "paused"
        } else {
            match self.engine.output(&d.info.id) {
                Some(o) if o.state == SinkState::Playing => {
                    level = o.level;
                    "playing"
                }
                Some(o) if o.state == SinkState::Error => {
                    detail = o.error.unwrap_or_default();
                    "error"
                }
                _ => "connecting",
            }
        };
        let (volume, volume_max) = match d.vol {
            Some(_) => (d.os_volume, 100),
            None => (
                (d.settings.volume() * 100.0).round() as i32,
                (MAX_VOLUME * 100.0) as i32,
            ),
        };
        RowData {
            id: d.info.id.as_str().into(),
            name: name.into(),
            sub: sub.into(),
            icon: icon_for(d.info.kind).into(),
            on: d.on,
            volume,
            volume_max,
            delay: d.settings.delay_ms() as i32,
            state: state.into(),
            detail: detail.into(),
            level: level.clamp(0.0, 1.0),
            first,
        }
    }

    pub fn refresh(&mut self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let running = self.engine.is_running();

        match self.source() {
            Some(s) => {
                let data = self.source_data(s);
                if ui.get_source() != data {
                    ui.set_source(data);
                }
                ui.set_has_source(true);
            }
            None => ui.set_has_source(false),
        }

        let rows: Vec<RowData> = self
            .devices
            .iter()
            .filter(|d| !d.info.is_default)
            .enumerate()
            .map(|(i, d)| self.row_data(d, i == 0))
            .collect();
        if rows.len() == self.rows.row_count() {
            for (i, r) in rows.into_iter().enumerate() {
                if self.rows.row_data(i).as_ref() != Some(&r) {
                    self.rows.set_row_data(i, r);
                }
            }
        } else {
            self.rows.set_vec(rows);
        }

        let any_on = self.any_mirror_on();
        let playing = self
            .devices
            .iter()
            .filter(|d| {
                !d.info.is_default
                    && d.on
                    && running
                    && self
                        .engine
                        .output(&d.info.id)
                        .is_some_and(|o| o.state == SinkState::Playing)
            })
            .count();
        let status = if !any_on {
            String::new()
        } else if self.store.data.paused {
            "Paused".into()
        } else if playing > 0 {
            format!(
                "Also playing on {playing} device{}",
                if playing == 1 { "" } else { "s" }
            )
        } else {
            "Starting…".into()
        };
        set_if(&ui, AppWindow::get_status, AppWindow::set_status, status.into());
        ui.set_running(running);
        ui.set_any_on(any_on);

        let capture_error = if running {
            self.engine.capture_error().unwrap_or_default()
        } else {
            String::new()
        };
        set_if(
            &ui,
            AppWindow::get_capture_error,
            AppWindow::set_capture_error,
            capture_error.into(),
        );

        if self.flash.as_ref().is_some_and(|(_, _, t)| t.elapsed() > FLASH_FOR) {
            self.flash = None;
        }
        let (notice, error) = match &self.flash {
            Some((text, error, _)) => (text.clone(), *error),
            None => (self.update_notice.clone(), false),
        };
        set_if(&ui, AppWindow::get_notice, AppWindow::set_notice, notice.into());
        ui.set_notice_error(error);

        let source_bt = self.source().is_some_and(|d| d.info.kind == DeviceKind::Bluetooth);
        let bt_mirrored = self
            .devices
            .iter()
            .any(|d| d.on && !d.info.is_default && d.info.kind == DeviceKind::Bluetooth);
        let tip = bt_mirrored && !source_bt && !self.tip_dismissed;
        ui.set_tip_visible(tip);
        if tip {
            set_if(
                &ui,
                AppWindow::get_tip,
                AppWindow::set_tip,
                format!(
                    "Bluetooth plays 100–200 ms late, and only the devices below can be delayed. \
                     For the best sync, make your Bluetooth device the default output ({}) and delay the others.",
                    platform::default_device_hint()
                )
                .into(),
            );
        }
    }
}

fn set_if(ui: &AppWindow, get: fn(&AppWindow) -> SharedString, set: fn(&AppWindow, SharedString), v: SharedString) {
    if get(ui) != v {
        set(ui, v);
    }
}

fn icon_for(kind: DeviceKind) -> &'static str {
    match kind {
        DeviceKind::Bluetooth => "bluetooth",
        DeviceKind::Wired => "headphones",
        DeviceKind::Speakers => "speaker",
        DeviceKind::Usb => "usb",
        DeviceKind::Hdmi => "monitor",
        _ => "wave",
    }
}

fn wire_callbacks(ui: &AppWindow, ctl: &Rc<RefCell<Controller>>) {
    let c = ctl.clone();
    ui.on_toggled(move |id, v| c.borrow_mut().on_toggled(&id, v));
    let c = ctl.clone();
    ui.on_volume_changed(move |id, v| c.borrow_mut().on_volume(&id, v));
    let c = ctl.clone();
    ui.on_delay_changed(move |id, v| c.borrow_mut().on_delay(&id, v));
    let c = ctl.clone();
    ui.on_test(move |id| c.borrow_mut().test(&id));
    let c = ctl.clone();
    ui.on_pause_toggled(move || c.borrow_mut().toggle_pause());
    let c = ctl.clone();
    ui.on_refresh(move || c.borrow_mut().rescan());
    let c = ctl.clone();
    ui.on_open_settings(move || {
        if !platform::open_sound_settings() {
            c.borrow_mut().flash(
                "No sound settings app found. On Linux, install pavucontrol.".into(),
                true,
            );
        }
    });
    let c = ctl.clone();
    ui.on_toggle_theme(move || c.borrow_mut().toggle_theme());
    let c = ctl.clone();
    ui.on_tip_closed(move || c.borrow_mut().dismiss_tip());
}

/// Open the window and run until it is closed.
pub fn run(backend: Arc<dyn Backend>) -> anyhow::Result<()> {
    let ui = AppWindow::new()?;
    platform::set_app_id();
    let store = Store::open(platform::config_file());
    if let Some(g) = store.data.window {
        ui.window()
            .set_size(slint::PhysicalSize::new(g.width.max(400), g.height.max(300)));
        if g.x > -200 && g.y > -50 {
            ui.window().set_position(slint::PhysicalPosition::new(g.x, g.y));
        }
    }
    let ctl = Controller::new(backend, &ui, store);
    ctl.borrow_mut().start_watcher();
    ctl.borrow_mut().start_updater();

    let timer = slint::Timer::default();
    {
        let c = ctl.clone();
        timer.start(slint::TimerMode::Repeated, Duration::from_millis(33), move || {
            c.borrow_mut().tick()
        });
    }
    {
        let c = ctl.clone();
        let weak = ui.as_weak();
        ui.window().on_close_requested(move || {
            if let Some(ui) = weak.upgrade() {
                let (size, pos) = (ui.window().size(), ui.window().position());
                c.borrow_mut().store.data.window = Some(store::Geometry {
                    width: size.width,
                    height: size.height,
                    x: pos.x,
                    y: pos.y,
                });
            }
            c.borrow_mut().shutdown();
            slint::CloseRequestResponse::HideWindow
        });
    }
    ui.show()?;
    slint::run_event_loop()?;
    ctl.borrow_mut().shutdown();
    Ok(())
}
