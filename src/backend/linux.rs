//! PulseAudio-protocol backend for Linux. PipeWire speaks the same protocol
//! (`pipewire-pulse`), so this covers both sound servers.
//!
//! * Every stream has its own connection and main loop, driven by the thread that opened
//!   it: waiting means waiting for the server's next request, never sleep-polling.
//! * One background "control" connection keeps a live [`Snapshot`] of devices, volumes
//!   and routing. Volume reads come from it, so the UI thread never waits on the server.
//! * A stream must stay on the device it was opened for. If the device vanishes, the
//!   server may move the stream to the default output, which is what we capture: a
//!   feedback loop. So moves are refused, and where a stream landed is checked.

use super::routing::{Graph, Group, SinkNode, StreamNode};
use super::{Backend, CaptureStream, RenderStream, SAMPLE_RATE, VolumeControl};
use crate::devices::{DeviceInfo, PlatformHints, classify};
use crate::dsp::Frame;
use crate::engine::EngineConfig;
use anyhow::{Context as _, Result, anyhow, bail};
use libpulse_binding as pulse;
use pulse::callbacks::ListResult;
use pulse::context::subscribe::InterestMaskSet;
use pulse::context::{Context, FlagSet as ContextFlags, State as ContextState};
use pulse::def::{BufferAttr, SinkFlagSet};
use pulse::mainloop::api::Mainloop as _;
use pulse::mainloop::events::io::FlagSet as IoFlags;
use pulse::mainloop::standard::Mainloop;
use pulse::proplist::Proplist;
use pulse::sample::{Format, Spec};
use pulse::stream::{FlagSet as StreamFlags, PeekResult, SeekMode, State as StreamState, Stream};
use pulse::time::MicroSeconds;
use pulse::volume::{ChannelVolumes, Volume};
use std::cell::{Cell, RefCell};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant};

const APP_NAME: &str = "Unison Audio";
const APP_ID: &str = "unison-audio";
const FRAME_BYTES: usize = size_of::<Frame>();
/// PipeWire works in cycles of 2^n frames. A packet size that doesn't fit them (10 ms = 480)
/// makes packets arrive in uneven bursts: measured 16 ms of jitter instead of 7.
const CAPTURE_PACKET_FRAMES: u32 = 256;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
/// Usually about a millisecond; the UI thread waits for it.
const MUTE_TIMEOUT: Duration = Duration::from_millis(300);
/// How long a new stream may take to settle on its device (filters are linked in late).
const PLACE_TIMEOUT: Duration = Duration::from_millis(700);

pub struct PulseBackend {
    control: Arc<Control>,
}

impl PulseBackend {
    pub fn new() -> Result<Self> {
        Ok(Self {
            control: Control::start()?,
        })
    }
}

impl Backend for PulseBackend {
    fn list_outputs(&self) -> Result<Vec<DeviceInfo>> {
        let snap = self.control.ready_snapshot()?;
        let default = snap.default_sink.as_deref();
        Ok(snap
            .sinks
            .iter()
            .filter(|s| snap.graph.find(&s.name).is_some_and(|n| snap.graph.offered(n, default)))
            .map(|s| DeviceInfo {
                id: s.name.clone(),
                name: s.label.clone(),
                kind: classify(&s.label, &s.name, &s.hints),
                channels: s.volume.len() as u16,
                is_default: default == Some(s.name.as_str()),
            })
            .collect())
    }

    fn open_capture(&self, device_id: &str) -> Result<Box<dyn CaptureStream>> {
        let monitor = {
            let snap = self.control.ready_snapshot()?;
            let sink = snap.sinks.iter().find(|s| s.name == device_id);
            sink.context("the device is not connected")?.monitor.clone()
        };
        let mut conn = Connection::open()?;
        let mut stream = conn.new_stream("Capture")?;
        let attr = BufferAttr {
            maxlength: u32::MAX,
            tlength: u32::MAX,
            prebuf: u32::MAX,
            minreq: u32::MAX,
            fragsize: CAPTURE_PACKET_FRAMES * FRAME_BYTES as u32,
        };
        let flags = StreamFlags::ADJUST_LATENCY | StreamFlags::DONT_MOVE;
        stream
            .connect_record(Some(&monitor), Some(&attr), flags)
            .map_err(pa_err)
            .context("start capture")?;
        conn.wait_ready(&stream)?;
        Ok(Box::new(PulseCapture { stream, conn }))
    }

    fn open_render(&self, device_id: &str, buffer_ms: f64) -> Result<Box<dyn RenderStream>> {
        // Asking for a device that is gone would play on the default output instead.
        let known = self.control.ready_snapshot()?.graph.find(device_id).is_some();
        if !known {
            bail!("the device is not connected");
        }
        let mut conn = Connection::open()?;
        let mut stream = conn.new_stream("Playback")?;
        let tlength = ms_to_bytes(buffer_ms);
        let attr = BufferAttr {
            maxlength: u32::MAX,
            tlength,
            prebuf: 0, // start at once, and never stop to refill
            minreq: u32::MAX,
            fragsize: u32::MAX,
        };
        // RELATIVE_VOLUME: 100% of the device's volume, also where "flat volumes" is on
        // (there an absolute 100% would push the whole device to full volume).
        let flags = StreamFlags::ADJUST_LATENCY
            | StreamFlags::DONT_MOVE
            | StreamFlags::START_UNMUTED
            | StreamFlags::RELATIVE_VOLUME;
        let mut volume = ChannelVolumes::default();
        volume.set(2, Volume::NORMAL);
        let moved = Rc::new(Cell::new(false));
        let flag = moved.clone();
        stream.set_moved_callback(Some(Box::new(move || flag.set(true))));
        stream
            .connect_playback(Some(device_id), Some(&attr), flags, Some(&volume), None)
            .map_err(pa_err)
            .context("open playback")?;
        conn.wait_ready(&stream)?;
        let bytes = stream.get_buffer_attr().map_or(tlength, |a| a.tlength);
        let mut render = PulseRender {
            stream,
            conn,
            moved,
            control: self.control.clone(),
            device_id: device_id.to_string(),
            buffer_frames: bytes as usize / FRAME_BYTES,
        };
        render.wait_placed()?;
        Ok(Box::new(render))
    }

    fn volume_control(&self, device_id: &str) -> Option<Box<dyn VolumeControl>> {
        Some(Box::new(SinkVolume {
            id: device_id.to_string(),
            control: self.control.clone(),
        }))
    }

    fn thread_init(&self) {}

    /// PipeWire yes. PulseAudio itself applies a volume that is set in software before we
    /// can record, so there the mirrors follow the source's volume and mute.
    fn capture_ignores_volume(&self) -> bool {
        self.control.ready_snapshot().is_ok_and(|s| s.pipewire)
    }

    /// A Bluetooth source delivers in bursts (measured: 17 ms of jitter), which the 15 ms
    /// default queue can't cover without gaps. Smaller capture packets make up for the
    /// extra queue. The lower cap drops the backlog a device can deliver when it wakes up.
    fn engine_config(&self) -> EngineConfig {
        EngineConfig {
            target_queue_ms: 20.0,
            max_queue_ms: 60.0,
            ..EngineConfig::default()
        }
    }

    fn supports_loopback(&self) -> bool {
        true
    }
}

fn pa_err(e: pulse::error::PAErr) -> anyhow::Error {
    anyhow!("{}", e.to_string().unwrap_or_else(|| "sound server error".into()))
}

fn ms_to_bytes(ms: f64) -> u32 {
    (ms * SAMPLE_RATE as f64 / 1000.0) as u32 * FRAME_BYTES as u32
}

// ------------------------------------------------------------------------ connections

/// One connection to the sound server, used only on the thread that opened it.
struct Connection {
    // Field order matters: the context goes before the main loop it runs on.
    context: Context,
    mainloop: Mainloop,
}

impl Connection {
    fn open() -> Result<Self> {
        let mut props = Proplist::new().context("out of memory")?;
        for (k, v) in [
            ("application.name", APP_NAME),
            ("application.id", APP_ID),
            ("application.icon_name", APP_ID),
        ] {
            let _ = props.set_str(k, v);
        }
        let mainloop = Mainloop::new().context("out of memory")?;
        let mut context = Context::new_with_proplist(&mainloop, APP_NAME, &props).context("out of memory")?;
        context
            .connect(None, ContextFlags::NOFLAGS, None)
            .map_err(pa_err)
            .context("connect to the sound server")?;
        let mut conn = Self { context, mainloop };
        let deadline = Instant::now() + CONNECT_TIMEOUT;
        loop {
            match conn.context.get_state() {
                ContextState::Ready => return Ok(conn),
                ContextState::Failed | ContextState::Terminated => {
                    return Err(pa_err(conn.context.errno())).context("connect to the sound server");
                }
                _ if Instant::now() >= deadline => bail!("the sound server does not answer"),
                _ => conn.step(Duration::from_millis(100))?,
            }
        }
    }

    /// Handle events, waiting up to `timeout` for the first one.
    fn step(&mut self, timeout: Duration) -> Result<()> {
        let us = MicroSeconds(timeout.as_micros() as u64);
        self.mainloop.prepare(Some(us)).map_err(pa_err)?;
        self.mainloop.poll().map_err(pa_err)?;
        self.mainloop.dispatch().map_err(pa_err)?;
        Ok(())
    }

    /// Handle what is pending (this is also what sends queued data). Never blocks.
    fn flush(&mut self) -> Result<()> {
        for _ in 0..16 {
            match self.mainloop.iterate(false) {
                pulse::mainloop::standard::IterateResult::Success(0) => break,
                pulse::mainloop::standard::IterateResult::Success(_) => {}
                pulse::mainloop::standard::IterateResult::Err(e) => return Err(pa_err(e)),
                pulse::mainloop::standard::IterateResult::Quit(_) => bail!("connection closed"),
            }
        }
        Ok(())
    }

    fn new_stream(&mut self, name: &str) -> Result<Stream> {
        let spec = Spec {
            format: Format::FLOAT32NE,
            channels: 2,
            rate: SAMPLE_RATE,
        };
        let mut props = Proplist::new().context("out of memory")?;
        for (k, v) in [
            // WirePlumber: stay put, and don't apply a volume or device remembered
            // from another of our streams (they all look alike to it).
            ("node.dont-reconnect", "true"),
            ("node.dont-fallback", "true"),
            ("state.restore-props", "false"),
            ("state.restore-target", "false"),
        ] {
            let _ = props.set_str(k, v);
        }
        Stream::new_with_proplist(&mut self.context, name, &spec, None, &mut props)
            .ok_or_else(|| pa_err(self.context.errno()))
    }

    fn check(&self, stream: &Stream) -> Result<()> {
        match stream.get_state() {
            StreamState::Failed | StreamState::Terminated => {
                let e = self.context.errno();
                log::debug!("stream ended: {}", pa_err(e));
                bail!("the device was disconnected")
            }
            _ => Ok(()),
        }
    }

    fn wait_ready(&mut self, stream: &Stream) -> Result<()> {
        let deadline = Instant::now() + CONNECT_TIMEOUT;
        loop {
            self.check(stream)?;
            if stream.get_state() == StreamState::Ready {
                return Ok(());
            }
            if Instant::now() >= deadline {
                bail!("the device does not answer");
            }
            self.step(Duration::from_millis(100))?;
        }
    }

    /// Handle events until `amount(stream)` is above zero or the timeout passes.
    fn wait_for(&mut self, stream: &Stream, timeout_ms: u32, amount: fn(&Stream) -> Option<usize>) -> Result<()> {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms as u64);
        self.flush()?;
        loop {
            self.check(stream)?;
            let left = deadline.saturating_duration_since(Instant::now());
            if amount(stream).unwrap_or(0) >= FRAME_BYTES || left.is_zero() {
                return Ok(());
            }
            self.step(left)?;
        }
    }
}

struct PulseCapture {
    stream: Stream,
    conn: Connection,
}

impl CaptureStream for PulseCapture {
    fn read(&mut self, out: &mut Vec<Frame>, timeout_ms: u32) -> Result<()> {
        self.conn.wait_for(&self.stream, timeout_ms, Stream::readable_size)?;
        loop {
            match self.stream.peek().map_err(pa_err)? {
                PeekResult::Empty => return Ok(()),
                PeekResult::Hole(bytes) => out.extend(std::iter::repeat_n([0.0; 2], bytes / FRAME_BYTES)),
                PeekResult::Data(bytes) => out.extend(
                    bytes
                        .as_chunks::<FRAME_BYTES>()
                        .0
                        .iter()
                        .map(|b| bytemuck::pod_read_unaligned::<Frame>(b)),
                ),
            }
            self.stream.discard().map_err(pa_err)?;
        }
    }
}

impl Drop for PulseCapture {
    fn drop(&mut self) {
        let _ = self.stream.disconnect();
        let _ = self.conn.flush();
    }
}

struct PulseRender {
    stream: Stream,
    conn: Connection,
    moved: Rc<Cell<bool>>,
    control: Arc<Control>,
    device_id: String,
    buffer_frames: usize,
}

impl PulseRender {
    fn is_placed(&self) -> bool {
        let landed = self.stream.get_device_name().unwrap_or_default();
        self.control.lock().snap.graph.is_placed(&self.device_id, &landed)
    }

    /// Nothing has been written yet, so waiting here is silent wherever the stream is.
    fn wait_placed(&mut self) -> Result<()> {
        let deadline = Instant::now() + PLACE_TIMEOUT;
        while !self.is_placed() {
            self.conn.check(&self.stream)?;
            if Instant::now() >= deadline {
                bail!("the sound server sent this device's sound somewhere else");
            }
            self.conn.step(Duration::from_millis(20))?;
        }
        self.moved.set(false);
        Ok(())
    }
}

impl RenderStream for PulseRender {
    fn buffer_frames(&self) -> usize {
        self.buffer_frames
    }

    fn wait(&mut self, timeout_ms: u32) -> Result<()> {
        self.conn.wait_for(&self.stream, timeout_ms, Stream::writable_size)?;
        if self.moved.replace(false) && !self.is_placed() {
            bail!("the device was disconnected");
        }
        Ok(())
    }

    fn writable_frames(&mut self) -> Result<usize> {
        self.conn.check(&self.stream)?;
        Ok(self.stream.writable_size().unwrap_or(0) / FRAME_BYTES)
    }

    fn write(&mut self, frames: &[Frame]) -> Result<()> {
        if frames.is_empty() {
            return Ok(());
        }
        self.stream
            .write_copy(bytemuck::cast_slice(frames), 0, SeekMode::Relative)
            .map_err(pa_err)?;
        self.conn.flush()
    }
}

impl Drop for PulseRender {
    fn drop(&mut self) {
        self.stream.set_moved_callback(None);
        let _ = self.stream.disconnect();
        let _ = self.conn.flush();
    }
}

// ------------------------------------------------------------------------ live device state

#[derive(Clone)]
struct SinkRecord {
    name: String,
    /// `<port> (<product>)` like Windows names, or just the product.
    label: String,
    monitor: String,
    hints: PlatformHints,
    volume: ChannelVolumes,
    muted: bool,
}

#[derive(Default, Clone)]
struct Snapshot {
    default_sink: Option<String>,
    /// The server is PipeWire, not PulseAudio itself.
    pipewire: bool,
    sinks: Vec<SinkRecord>,
    graph: Graph,
}

enum Command {
    Volume(String, ChannelVolumes),
    Mute(String, bool),
}

struct ControlState {
    snap: Snapshot,
    /// The snapshot is live. Otherwise `error` says why not.
    connected: bool,
    error: Option<String>,
    /// Volume changes sent but not confirmed. Until then the server's own reports may
    /// be older than what we show, so they don't overwrite it.
    in_flight: usize,
    /// Volume changes ever made. A report requested before the latest one is outdated.
    changes: u64,
}

struct Control {
    state: Mutex<ControlState>,
    changed: Condvar,
    /// Signalled when `in_flight` drops.
    confirmed: Condvar,
    commands: Mutex<mpsc::Sender<Command>>,
    /// Writing a byte here wakes the control thread.
    waker: UnixStream,
}

impl Control {
    fn start() -> Result<Arc<Self>> {
        let (tx, rx) = mpsc::channel();
        let (waker, wake_rx) = UnixStream::pair().context("create wake-up socket")?;
        waker.set_nonblocking(true)?;
        wake_rx.set_nonblocking(true)?;
        let control = Arc::new(Self {
            state: Mutex::new(ControlState {
                snap: Snapshot::default(),
                connected: false,
                error: None,
                in_flight: 0,
                changes: 0,
            }),
            changed: Condvar::new(),
            confirmed: Condvar::new(),
            commands: Mutex::new(tx),
            waker,
        });
        let weak = Arc::downgrade(&control);
        std::thread::Builder::new()
            .name("pulse-control".into())
            .spawn(move || {
                let wake_rx = Rc::new(wake_rx);
                while let Some(control) = weak.upgrade() {
                    let result = Connection::open();
                    let e = match result {
                        Ok(conn) => {
                            drop(control);
                            match control_loop(conn, &weak, &rx, &wake_rx) {
                                Ok(()) => return, // the backend is gone
                                Err(e) => e,
                            }
                        }
                        Err(e) => {
                            drop(control);
                            e
                        }
                    };
                    let Some(control) = weak.upgrade() else { return };
                    log::warn!("sound server: {e:#}");
                    let mut s = control.lock();
                    s.connected = false;
                    s.error = Some(format!("{e:#}"));
                    s.in_flight = 0;
                    drop(s);
                    control.changed.notify_all();
                    drop(control);
                    while rx.try_recv().is_ok() {}
                    std::thread::sleep(Duration::from_secs(1)); // e.g. the server restarts
                }
            })
            .context("start the sound server thread")?;
        Ok(control)
    }

    fn lock(&self) -> MutexGuard<'_, ControlState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn ready_snapshot(&self) -> Result<Snapshot> {
        let (s, _) = self
            .changed
            .wait_timeout_while(self.lock(), CONNECT_TIMEOUT, |s| !s.connected && s.error.is_none())
            .unwrap_or_else(|e| e.into_inner());
        if s.connected {
            return Ok(s.snap.clone());
        }
        bail!("{}", s.error.as_deref().unwrap_or("the sound server does not answer"))
    }

    fn send(&self, state: &mut ControlState, command: Command) {
        state.in_flight += 1;
        state.changes += 1;
        let _ = self.commands.lock().unwrap_or_else(|e| e.into_inner()).send(command);
        let _ = (&self.waker).write(&[1]);
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        let _ = (&self.waker).write(&[1]);
    }
}

/// Answers collected for the next snapshot; the four lists arrive one by one.
#[derive(Default)]
struct Building {
    snap: Snapshot,
    monitors: Vec<(u32, u32)>, // (source index, sink index)
    recording: Vec<(u32, Vec<Group>)>,
    left: usize,
    /// `ControlState::changes` when the lists were requested.
    changes: u64,
}

/// Runs until the connection breaks (`Err`) or the backend is dropped (`Ok`).
fn control_loop(
    mut conn: Connection,
    control: &std::sync::Weak<Control>,
    commands: &mpsc::Receiver<Command>,
    wake: &Rc<UnixStream>,
) -> Result<()> {
    let dirty = Rc::new(Cell::new(true));
    let d = dirty.clone();
    conn.context
        .set_subscribe_callback(Some(Box::new(move |_, _, _| d.set(true))));
    let mask =
        InterestMaskSet::SINK | InterestMaskSet::SERVER | InterestMaskSet::SINK_INPUT | InterestMaskSet::SOURCE_OUTPUT;
    conn.context.subscribe(mask, |_| {});

    let w = wake.clone();
    let _wake_event = conn
        .mainloop
        .new_io_event(
            wake.as_raw_fd(),
            IoFlags::INPUT,
            Box::new(move |_, _, _| while (&*w).read(&mut [0u8; 64]).is_ok_and(|n| n > 0) {}),
        )
        .context("watch the wake-up socket")?;

    let building: Rc<RefCell<Building>> = Rc::default();
    let mut querying = false;
    loop {
        if matches!(
            conn.context.get_state(),
            ContextState::Failed | ContextState::Terminated
        ) {
            bail!("connection lost");
        }
        let Some(ctl) = control.upgrade() else { return Ok(()) };
        // read before sending the commands: one that comes in later counts as newer
        let changes = ctl.lock().changes;
        while let Ok(command) = commands.try_recv() {
            let (weak, d) = (control.clone(), dirty.clone());
            let done: Box<dyn FnMut(bool)> = Box::new(move |_| {
                if let Some(c) = weak.upgrade() {
                    let mut s = c.lock();
                    s.in_flight = s.in_flight.saturating_sub(1);
                    drop(s);
                    c.confirmed.notify_all();
                }
                d.set(true); // read back what the device really does
            });
            let mut ask = conn.context.introspect();
            match command {
                Command::Volume(id, v) => ask.set_sink_volume_by_name(&id, &v, Some(done)),
                Command::Mute(id, m) => ask.set_sink_mute_by_name(&id, m, Some(done)),
            };
        }
        if querying && building.borrow().left == 0 {
            querying = false;
            publish(&ctl, building.take());
        }
        if !querying && dirty.replace(false) {
            querying = true;
            query(&conn.context, &building, changes);
        }
        drop(ctl);
        conn.step(Duration::from_secs(5))?;
    }
}

fn query(context: &Context, building: &Rc<RefCell<Building>>, changes: u64) {
    *building.borrow_mut() = Building {
        left: 4,
        changes,
        ..Default::default()
    };
    let ask = context.introspect();
    let b = building.clone();
    ask.get_server_info(move |info| {
        let mut b = b.borrow_mut();
        b.snap.default_sink = info.default_sink_name.as_ref().map(|s| s.to_string());
        let server = info.server_name.as_deref().unwrap_or_default();
        b.snap.pipewire = server.contains("PipeWire");
        b.left -= 1;
    });
    let b = building.clone();
    ask.get_sink_info_list(move |r| {
        let mut b = b.borrow_mut();
        let ListResult::Item(s) = r else {
            b.left -= 1;
            return;
        };
        let name = s.name.as_deref().unwrap_or_default().to_string();
        b.monitors.push((s.monitor_source, s.index));
        b.snap.graph.sinks.push(SinkNode {
            index: s.index,
            name: name.clone(),
            groups: groups(&s.proplist, s.owner_module),
            smart_filter: s.proplist.get_str("filter.smart").as_deref() == Some("true"),
        });
        let port = s.active_port.as_ref();
        let (label, form_factor) = label(
            s.description.as_deref().unwrap_or(&name),
            s.proplist.get_str("device.description").as_deref(),
            port.and_then(|p| p.name.as_deref()).unwrap_or_default(),
            port.and_then(|p| p.description.as_deref()).unwrap_or_default(),
        );
        let real = s.flags.intersects(SinkFlagSet::HARDWARE | SinkFlagSet::NETWORK) || name.starts_with("bluez");
        b.snap.sinks.push(SinkRecord {
            label,
            monitor: s
                .monitor_source_name
                .as_deref()
                .map_or_else(|| format!("{name}.monitor"), str::to_string),
            hints: PlatformHints {
                enumerator: (!real).then(|| "ROOT".to_string()),
                form_factor,
            },
            volume: s.volume,
            muted: s.mute,
            name,
        });
    });
    let b = building.clone();
    ask.get_sink_input_info_list(move |r| {
        let mut b = b.borrow_mut();
        match r {
            ListResult::Item(i) => b.snap.graph.playing.push(StreamNode {
                sink: i.sink,
                groups: groups(&i.proplist, i.owner_module),
            }),
            _ => b.left -= 1,
        }
    });
    let b = building.clone();
    ask.get_source_output_info_list(move |r| {
        let mut b = b.borrow_mut();
        match r {
            ListResult::Item(o) => b.recording.push((o.source, groups(&o.proplist, o.owner_module))),
            _ => b.left -= 1,
        }
    });
}

fn publish(control: &Control, mut new: Building) {
    for (source, groups) in new.recording {
        if let Some(&(_, sink)) = new.monitors.iter().find(|(m, _)| *m == source) {
            new.snap.graph.recording.push(StreamNode { sink, groups });
        }
    }
    let mut s = control.lock();
    if s.in_flight > 0 || s.changes != new.changes {
        for old in &s.snap.sinks {
            if let Some(n) = new.snap.sinks.iter_mut().find(|n| n.name == old.name) {
                (n.volume, n.muted) = (old.volume, old.muted);
            }
        }
    }
    s.snap = new.snap;
    s.connected = true;
    s.error = None;
    drop(s);
    control.changed.notify_all();
}

fn groups(props: &Proplist, module: Option<u32>) -> Vec<Group> {
    let link = props.get_str("node.link-group").map(Group::Link);
    link.into_iter().chain(module.map(Group::Module)).collect()
}

/// Name a sink the way Windows does, `Headphones (Product)`, so the shared naming code
/// works, plus the matching Windows form factor. "Built-in Audio Analog Stereo" says
/// nothing; the active port knows whether it is the speakers or the headphone jack.
fn label(description: &str, product: Option<&str>, port: &str, port_name: &str) -> (String, Option<u32>) {
    let port = port.to_ascii_lowercase();
    let form_factor = [
        ("headset", 5),
        ("headphone", 3),
        ("lineout", 2),
        ("speaker", 1),
        ("hdmi", 9),
        ("iec958", 8),
    ]
    .iter()
    .find(|(word, _)| port.contains(word))
    .map(|p| p.1);
    match (form_factor, product) {
        (Some(_), product) if !port_name.is_empty() => {
            let product = product.unwrap_or(description);
            // the shared parser wants exactly one pair of brackets, around the product
            let port_name = port_name.replace(['(', ')'], "");
            (format!("{port_name} ({product})"), form_factor)
        }
        _ => (description.to_string(), form_factor),
    }
}

/// The volume of one sink, as the system mixer shows it.
struct SinkVolume {
    id: String,
    control: Arc<Control>,
}

impl SinkVolume {
    fn read<T>(&self, f: impl Fn(&SinkRecord) -> T) -> Result<T> {
        let s = self.control.lock();
        let sink = s.snap.sinks.iter().find(|x| x.name == self.id);
        sink.filter(|_| s.connected)
            .map(f)
            .context("the device is not connected")
    }

    fn change(&self, f: impl Fn(&mut SinkRecord) -> Command) -> Result<()> {
        let mut s = self.control.lock();
        if !s.connected {
            bail!("the sound server is not running");
        }
        let sink = s.snap.sinks.iter_mut().find(|x| x.name == self.id);
        let command = f(sink.context("the device is not connected")?);
        self.control.send(&mut s, command);
        Ok(())
    }
}

impl VolumeControl for SinkVolume {
    fn volume(&mut self) -> Result<f32> {
        // Linux allows more than 100%; the slider ends there.
        self.read(|s| (s.volume.max().0 as f32 / Volume::NORMAL.0 as f32).min(1.0))
    }

    fn set_volume(&mut self, value: f32) -> Result<()> {
        let v = Volume((value.clamp(0.0, 1.0) * Volume::NORMAL.0 as f32).round() as u32);
        self.change(|s| {
            // scaling keeps the left/right balance, but can't bring back silence
            if s.volume.max().0 == 0 || s.volume.scale(v).is_none() {
                let channels = s.volume.len();
                s.volume.set(channels, v);
            }
            Command::Volume(s.name.clone(), s.volume)
        })
    }

    fn muted(&mut self) -> Result<bool> {
        self.read(|s| s.muted)
    }

    fn set_muted(&mut self, muted: bool) -> Result<()> {
        self.change(|s| {
            s.muted = muted;
            Command::Mute(s.name.clone(), muted)
        })?;
        // The app unmutes the source right before it exits: make sure that gets through.
        let sent = &self.control.confirmed;
        let _ = sent.wait_timeout_while(self.control.lock(), MUTE_TIMEOUT, |s| s.connected && s.in_flight > 0);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::{DeviceKind, display_name};

    #[test]
    fn labels_come_from_the_active_port() {
        let ryzen = "Ryzen HD Audio Controller";
        let full = "Ryzen HD Audio Controller Analog Stereo";
        let l = |port, name| label(full, Some(ryzen), port, name);
        assert_eq!(
            l("analog-output-speaker", "Speakers"),
            (format!("Speakers ({ryzen})"), Some(1))
        );
        assert_eq!(
            l("analog-output-headphones", "Headphones"),
            (format!("Headphones ({ryzen})"), Some(3))
        );
        assert_eq!(l("", ""), (full.to_string(), None));
        let (name, _) = l("analog-output-speaker", "Speakers");
        assert_eq!(
            display_name(&name, DeviceKind::Speakers),
            ("Speakers".into(), ryzen.into())
        );
    }

    #[test]
    fn bluetooth_devices_keep_their_own_name() {
        let (name, _) = label("My Buds", Some("My Buds"), "headset-output", "Headset");
        assert_eq!(
            display_name(&name, DeviceKind::Bluetooth),
            ("My Buds".into(), "Bluetooth · Headset".into())
        );
    }
}
