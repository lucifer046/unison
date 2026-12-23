//! Render the real window to a PNG without showing it (software renderer).
//!
//!   cargo run --example screenshot -- out.png [--light] [--running] [--width 980] [--height 760] [--real]
//!
//! Uses made-up devices (FakeBackend below) unless `--real` is given; one of them is
//! "unplugged" to show the error state, unless `--healthy` is given. Look at the
//! result after every UI change, in both themes and at a narrow width (`--width 700`).

use slint::ComponentHandle;
use slint::Rgb8Pixel;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter, WindowEvent};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use unison_audio::backend::{Backend, CaptureStream, RenderStream, SAMPLE_RATE, VolumeControl};
use unison_audio::devices::{DeviceInfo, DeviceKind};
use unison_audio::dsp::Frame;
use unison_audio::gui::store::{SavedOutput, Store};
use unison_audio::gui::{AppWindow, Controller, Theme};

struct Offscreen(Rc<MinimalSoftwareWindow>);

impl Platform for Offscreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args.first().cloned().unwrap_or_else(|| "screenshot.png".into());
    let flag = |f: &str| args.iter().any(|a| a == f);
    let num = |f: &str, d: u32| {
        args.iter()
            .position(|a| a == f)
            .and_then(|i| args.get(i + 1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(d)
    };
    let (w, h, scale) = (num("--width", 980), num("--height", 760), 2.0f32);

    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(window.clone()))).unwrap();
    window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: scale });
    window.set_size(slint::PhysicalSize::new(
        (w as f32 * scale) as u32,
        (h as f32 * scale) as u32,
    ));

    let ui = AppWindow::new()?;
    let (backend, devices, mut store): (Arc<dyn Backend>, Vec<DeviceInfo>, Store) = if flag("--real") {
        let b = unison_audio::backend::default_backend()?;
        b.thread_init();
        let d = b.list_outputs()?;
        (b, d, Store::memory())
    } else {
        let (b, d) = FakeBackend::new();
        let mut s = Store::memory();
        for (id, on, delay) in [
            ("buds", true, 0),
            ("wh1000", false, 0),
            ("realtek", true, 140),
            ("lg", true, 0),
        ] {
            s.set_output(
                id,
                SavedOutput {
                    enabled: on,
                    volume: 1.0,
                    delay_ms: delay,
                },
            );
        }
        (Arc::new(b), d, s)
    };
    store.data.theme = Some(if flag("--light") { "light" } else { "dark" }.into());
    let ctl = Controller::new(backend, &ui, store);
    ui.global::<Theme>().set_dark(!flag("--light"));
    ctl.borrow_mut().set_paused(!flag("--running"));
    ctl.borrow_mut().apply_devices(devices);
    if flag("--running") {
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(1600) {
            ctl.borrow_mut().tick();
            slint::platform::update_timers_and_animations();
            std::thread::sleep(Duration::from_millis(30));
        }
    }
    ui.show()?;
    ctl.borrow_mut().tick();
    for _ in 0..6 {
        slint::platform::update_timers_and_animations();
        std::thread::sleep(Duration::from_millis(50));
    }

    let size = window.size();
    let mut buf = vec![Rgb8Pixel::new(0, 0, 0); (size.width * size.height) as usize];
    window.request_redraw();
    window.draw_if_needed(|r| {
        r.render(&mut buf, size.width as usize);
    });
    let file = std::fs::File::create(&out)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), size.width, size.height);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let bytes: Vec<u8> = buf.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
    enc.write_header()?.write_image_data(&bytes)?;
    ctl.borrow_mut().shutdown();
    println!("saved {out} ({}x{})", size.width, size.height);
    Ok(())
}

// ---------------------------------------------------------------------- fake devices

struct FakeBackend {
    volumes: Arc<Mutex<std::collections::HashMap<String, (f32, bool)>>>,
}

impl FakeBackend {
    fn new() -> (Self, Vec<DeviceInfo>) {
        let d = |id: &str, name: &str, kind, def| DeviceInfo {
            id: id.into(),
            name: name.into(),
            kind,
            channels: 2,
            is_default: def,
        };
        let devices = vec![
            d("wired", "Headphones (Studio One)", DeviceKind::Wired, true),
            d("buds", "Headphones (Aurora Buds 2)", DeviceKind::Bluetooth, false),
            d(
                "wh1000",
                "Headset (WH-1000XM4 Hands-Free)",
                DeviceKind::Bluetooth,
                false,
            ),
            d("realtek", "Speakers (Realtek(R) Audio)", DeviceKind::Speakers, false),
            d(
                "lg",
                "LG ULTRAGEAR (NVIDIA High Definition Audio)",
                DeviceKind::Hdmi,
                false,
            ),
        ];
        let volumes = devices.iter().map(|d| (d.id.clone(), (0.6, false))).collect();
        (
            Self {
                volumes: Arc::new(Mutex::new(volumes)),
            },
            devices,
        )
    }
}

impl Backend for FakeBackend {
    fn list_outputs(&self) -> anyhow::Result<Vec<DeviceInfo>> {
        Ok(FakeBackend::new().1)
    }
    fn open_capture(&self, _: &str) -> anyhow::Result<Box<dyn CaptureStream>> {
        Ok(Box::new(FakeCapture {
            start: Instant::now(),
            sent: 0,
        }))
    }
    fn open_render(&self, id: &str, _: f64) -> anyhow::Result<Box<dyn RenderStream>> {
        if id == "lg" && !std::env::args().any(|a| a == "--healthy") {
            anyhow::bail!("device unplugged");
        }
        Ok(Box::new(FakeRender {
            start: Instant::now(),
            played: 0,
        }))
    }
    fn volume_control(&self, id: &str) -> Option<Box<dyn VolumeControl>> {
        Some(Box::new(FakeVolume {
            id: id.into(),
            map: self.volumes.clone(),
        }))
    }
    fn thread_init(&self) {}
    fn supports_loopback(&self) -> bool {
        true
    }
}

struct FakeCapture {
    start: Instant,
    sent: usize,
}

impl CaptureStream for FakeCapture {
    fn read(&mut self, out: &mut Vec<Frame>, _: u32) -> anyhow::Result<()> {
        std::thread::sleep(Duration::from_millis(10));
        let due = (self.start.elapsed().as_secs_f64() * SAMPLE_RATE as f64) as usize;
        for i in self.sent..due {
            let v = (i as f32 * 0.05).sin() * 0.25;
            out.push([v, v]);
        }
        self.sent = due;
        Ok(())
    }
}

struct FakeRender {
    start: Instant,
    played: usize,
}

impl RenderStream for FakeRender {
    fn buffer_frames(&self) -> usize {
        960
    }
    fn wait(&mut self, _: u32) -> anyhow::Result<()> {
        std::thread::sleep(Duration::from_millis(10));
        Ok(())
    }
    fn writable_frames(&mut self) -> anyhow::Result<usize> {
        let due = (self.start.elapsed().as_secs_f64() * SAMPLE_RATE as f64) as usize + 960;
        Ok(due.saturating_sub(self.played).min(960))
    }
    fn write(&mut self, f: &[Frame]) -> anyhow::Result<()> {
        self.played += f.len();
        Ok(())
    }
}

struct FakeVolume {
    id: String,
    map: Arc<Mutex<std::collections::HashMap<String, (f32, bool)>>>,
}

impl VolumeControl for FakeVolume {
    fn volume(&mut self) -> anyhow::Result<f32> {
        Ok(self.map.lock().unwrap()[&self.id].0)
    }
    fn set_volume(&mut self, v: f32) -> anyhow::Result<()> {
        self.map.lock().unwrap().get_mut(&self.id).unwrap().0 = v;
        Ok(())
    }
    fn muted(&mut self) -> anyhow::Result<bool> {
        Ok(self.map.lock().unwrap()[&self.id].1)
    }
    fn set_muted(&mut self, m: bool) -> anyhow::Result<()> {
        self.map.lock().unwrap().get_mut(&self.id).unwrap().1 = m;
        Ok(())
    }
}
