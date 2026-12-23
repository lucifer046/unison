//! Multi-output mirroring engine.
//!
//! ```text
//! system default output ──(OS plays it natively)──► heard there (the "source")
//!        └── loopback capture thread ──fan-out──► Sink per ticked device
//!              queue → drift-locked varispeed → delay → gain → clip → device
//! ```
//!
//! * One capture thread, event-driven, pushes every packet into each sink's queue.
//! * Each sink has its own event-driven playback thread. It writes exactly what the
//!   device buffer can take, so nothing ever sleep-polls.
//! * A [`DriftController`] per sink keeps the queue at `target_queue_ms` by playing
//!   up to ±0.5% faster/slower, so devices stay locked instead of drifting apart.
//! * The source device is never a sink (it would play twice).

use crate::backend::{Backend, RenderStream, SAMPLE_RATE};
use crate::devices::DeviceInfo;
use crate::dsp::{
    DelayLine, DriftController, Frame, GainRamp, LevelMeter, VarispeedReader, clip, ms_to_frames, test_tone,
};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

pub const MAX_VOLUME: f32 = 1.5;
pub const MAX_DELAY_MS: u32 = 500;
const RETRY: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, Copy)]
pub struct EngineConfig {
    /// Device buffer for each output. Smaller = less latency, more risk of glitches.
    pub render_buffer_ms: f64,
    /// Queue level the drift controller holds (absorbs capture packet jitter).
    pub target_queue_ms: f64,
    /// Hard cap: beyond this the queue is cut back to target (after a stall).
    pub max_queue_ms: f64,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            render_buffer_ms: 20.0,
            target_queue_ms: 15.0,
            max_queue_ms: 150.0,
        }
    }
}

/// Per-output user settings, shared lock-free between UI and audio thread.
#[derive(Debug)]
pub struct OutputSettings {
    volume: AtomicU32,
    delay_ms: AtomicU32,
    muted: AtomicBool,
}

impl OutputSettings {
    pub fn new(volume: f32, delay_ms: u32) -> Arc<Self> {
        let s = Arc::new(Self {
            volume: AtomicU32::new(0),
            delay_ms: AtomicU32::new(0),
            muted: AtomicBool::new(false),
        });
        s.set_volume(volume);
        s.set_delay_ms(delay_ms);
        s
    }
    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume.load(Relaxed))
    }
    pub fn set_volume(&self, v: f32) {
        self.volume.store(v.clamp(0.0, MAX_VOLUME).to_bits(), Relaxed);
    }
    pub fn delay_ms(&self) -> u32 {
        self.delay_ms.load(Relaxed)
    }
    pub fn set_delay_ms(&self, ms: u32) {
        self.delay_ms.store(ms.min(MAX_DELAY_MS), Relaxed);
    }
    pub fn muted(&self) -> bool {
        self.muted.load(Relaxed)
    }
    pub fn set_muted(&self, m: bool) {
        self.muted.store(m, Relaxed);
    }
}

impl Default for OutputSettings {
    fn default() -> Self {
        Self {
            volume: AtomicU32::new(1.0f32.to_bits()),
            delay_ms: AtomicU32::new(0),
            muted: AtomicBool::new(false),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SinkState {
    Idle = 0,
    Starting = 1,
    Playing = 2,
    Error = 3,
}

impl SinkState {
    fn from_u8(v: u8) -> Self {
        match v {
            1 => SinkState::Starting,
            2 => SinkState::Playing,
            3 => SinkState::Error,
            _ => SinkState::Idle,
        }
    }
}

/// Health counters written by the audio thread, read by UI / tests / diagnostics.
#[derive(Debug, Default)]
struct SinkStats {
    state: AtomicU8,
    error: Mutex<Option<String>>,
    frames_played: AtomicU64,
    underruns: AtomicU64,
    frames_dropped: AtomicU64,
    gaps: AtomicU64,
    level: AtomicU32,
    ratio_ppm: AtomicU32, // (ratio - 1) * 1e6 + 1e6, so it stays unsigned
    queue_frames: AtomicU32,
}

/// Snapshot of one output for the UI.
#[derive(Debug, Clone)]
pub struct OutputStatus {
    pub id: String,
    pub name: String,
    pub state: SinkState,
    pub error: Option<String>,
    pub level: f32,
    pub frames_played: u64,
    pub underruns: u64,
    pub frames_dropped: u64,
    /// Times the queue ran empty and silence was played instead. Goes up by one when the
    /// source falls silent (Windows); while sound keeps playing, each one is audible.
    pub gaps: u64,
    /// Current drift correction in parts per million (+ = playing faster).
    pub drift_ppm: i64,
    pub queue_ms: f64,
}

struct Sink {
    device: DeviceInfo,
    settings: Arc<OutputSettings>,
    queue: Arc<Mutex<VecDeque<Frame>>>,
    stats: Arc<SinkStats>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Sink {
    fn start(&mut self, backend: Arc<dyn Backend>, cfg: EngineConfig) {
        if self.thread.as_ref().is_some_and(|t| !t.is_finished()) {
            return;
        }
        self.stop.store(false, Relaxed);
        self.stats.state.store(SinkState::Starting as u8, Relaxed);
        let (dev, settings, queue, stats, stop) = (
            self.device.clone(),
            self.settings.clone(),
            self.queue.clone(),
            self.stats.clone(),
            self.stop.clone(),
        );
        self.thread = Some(
            std::thread::Builder::new()
                .name(format!("sink:{}", dev.name))
                .spawn(move || sink_thread(backend, cfg, dev, settings, queue, stats, stop))
                .expect("spawn sink thread"),
        );
    }

    fn stop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.stats.state.store(SinkState::Idle as u8, Relaxed);
        self.stats.level.store(0, Relaxed);
    }

    fn status(&self) -> OutputStatus {
        let s = &self.stats;
        OutputStatus {
            id: self.device.id.clone(),
            name: self.device.name.clone(),
            state: SinkState::from_u8(s.state.load(Relaxed)),
            error: s.error.lock().unwrap().clone(),
            level: f32::from_bits(s.level.load(Relaxed)),
            frames_played: s.frames_played.load(Relaxed),
            underruns: s.underruns.load(Relaxed),
            frames_dropped: s.frames_dropped.load(Relaxed),
            gaps: s.gaps.load(Relaxed),
            drift_ppm: s.ratio_ppm.load(Relaxed) as i64 - 1_000_000,
            queue_ms: s.queue_frames.load(Relaxed) as f64 * 1000.0 / SAMPLE_RATE as f64,
        }
    }
}

fn sink_thread(
    backend: Arc<dyn Backend>,
    cfg: EngineConfig,
    dev: DeviceInfo,
    settings: Arc<OutputSettings>,
    queue: Arc<Mutex<VecDeque<Frame>>>,
    stats: Arc<SinkStats>,
    stop: Arc<AtomicBool>,
) {
    backend.thread_init();
    let mut delay = DelayLine::new(0);
    let mut gain = GainRamp::new(settings.volume());
    while !stop.load(Relaxed) {
        match backend.open_render(&dev.id, cfg.render_buffer_ms) {
            Ok(mut stream) => {
                stats.state.store(SinkState::Playing as u8, Relaxed);
                *stats.error.lock().unwrap() = None;
                queue.lock().unwrap().clear(); // start fresh: no stale audio
                if let Err(e) = play_loop(
                    &mut *stream,
                    cfg,
                    &settings,
                    &queue,
                    &stats,
                    &stop,
                    &mut delay,
                    &mut gain,
                ) {
                    fail(&stats, &dev, e);
                }
            }
            Err(e) => fail(&stats, &dev, e),
        }
        // back off before retrying (device unplugged, format refused, ...)
        pause_unless_stopped(&stop, RETRY);
    }
}

/// Sleep for `total`, but return within ~50 ms once `stop` is set: whoever stops the
/// engine (the UI thread) waits for these threads to finish.
fn pause_unless_stopped(stop: &AtomicBool, total: Duration) {
    let step = Duration::from_millis(50);
    let mut waited = Duration::ZERO;
    while !stop.load(Relaxed) && waited < total {
        std::thread::sleep(step);
        waited += step;
    }
}

fn fail(stats: &SinkStats, dev: &DeviceInfo, e: anyhow::Error) {
    log::warn!("output {} failed: {e:#}", dev.name);
    stats.state.store(SinkState::Error as u8, Relaxed);
    *stats.error.lock().unwrap() = Some(short_error(&e));
}

#[allow(clippy::too_many_arguments)]
fn play_loop(
    stream: &mut dyn RenderStream,
    cfg: EngineConfig,
    settings: &OutputSettings,
    queue: &Mutex<VecDeque<Frame>>,
    stats: &SinkStats,
    stop: &AtomicBool,
    delay: &mut DelayLine,
    gain: &mut GainRamp,
) -> anyhow::Result<()> {
    let sr = SAMPLE_RATE;
    let target = ms_to_frames(cfg.target_queue_ms, sr);
    let max_q = ms_to_frames(cfg.max_queue_ms, sr);
    let mut ctl = DriftController::new(target, sr);
    let mut reader = VarispeedReader::default();
    let mut block: Vec<Frame> = vec![[0.0; 2]; stream.buffer_frames().max(4096)];
    let mut meter = LevelMeter::default();
    let mut starved_frames = 0usize;
    let mut first = true;
    while !stop.load(Relaxed) {
        stream.wait(200)?;
        let n = stream.writable_frames()?.min(block.len());
        if n == 0 {
            continue;
        }
        if !first && n >= stream.buffer_frames() {
            stats.underruns.fetch_add(1, Relaxed); // device buffer ran completely dry
        }
        first = false;
        let out = &mut block[..n];
        let produced = {
            let mut q = queue.lock().unwrap();
            if q.len() > max_q {
                let excess = q.len() - target;
                q.drain(..excess);
                stats.frames_dropped.fetch_add(excess as u64, Relaxed);
                ctl.reset();
            }
            let level = q.len() as f64 + reader.buffered();
            stats.queue_frames.store(level as u32, Relaxed);
            let ratio = if starved_frames > 0 { 1.0 } else { ctl.update(level, n) };
            stats.ratio_ppm.store(((ratio - 1.0) * 1e6 + 1e6) as u32, Relaxed);
            reader.pull(&mut q, out, ratio)
        };
        if produced < n {
            // Source is silent (loopback sends nothing) or hiccuped: play silence.
            out[produced..].fill([0.0; 2]);
            if starved_frames == 0 {
                stats.gaps.fetch_add(1, Relaxed);
            }
            starved_frames += n - produced;
            if starved_frames > target * 4 {
                ctl.reset();
            }
        } else {
            starved_frames = 0;
        }
        delay.set_delay_frames(ms_to_frames(settings.delay_ms() as f64, sr));
        delay.process(out);
        gain.process(out, if settings.muted() { 0.0 } else { settings.volume() });
        clip(out);
        let lv = meter.update(out);
        stats.level.store(lv[0].max(lv[1]).to_bits(), Relaxed);
        stream.write(out)?;
        stats.frames_played.fetch_add(n as u64, Relaxed);
    }
    Ok(())
}

struct Shared {
    source_id: Mutex<Option<String>>,
    sinks: Mutex<HashMap<String, Sink>>,
    running: AtomicBool,
    stop: AtomicBool,
    source_level: [AtomicU32; 2],
    capture_error: Mutex<Option<String>>,
    frames_captured: AtomicU64,
}

/// Captures the source device and mirrors it to any number of outputs.
/// All methods take `&self`; share it as `Arc<Engine>`.
pub struct Engine {
    backend: Arc<dyn Backend>,
    cfg: EngineConfig,
    shared: Arc<Shared>,
    capture: Mutex<Option<JoinHandle<()>>>,
}

impl Engine {
    pub fn new(backend: Arc<dyn Backend>, cfg: EngineConfig) -> Self {
        Self {
            backend,
            cfg,
            shared: Arc::new(Shared {
                source_id: Mutex::new(None),
                sinks: Mutex::new(HashMap::new()),
                running: AtomicBool::new(false),
                stop: AtomicBool::new(false),
                source_level: [AtomicU32::new(0), AtomicU32::new(0)],
                capture_error: Mutex::new(None),
                frames_captured: AtomicU64::new(0),
            }),
            capture: Mutex::new(None),
        }
    }

    pub fn config(&self) -> EngineConfig {
        self.cfg
    }

    pub fn is_running(&self) -> bool {
        self.shared.running.load(Relaxed)
    }

    pub fn start(&self, source_id: &str) {
        self.set_source(source_id);
        if self.shared.running.swap(true, Relaxed) {
            return;
        }
        self.shared.stop.store(false, Relaxed);
        *self.shared.capture_error.lock().unwrap() = None;
        for sink in self.shared.sinks.lock().unwrap().values_mut() {
            sink.start(self.backend.clone(), self.cfg);
        }
        let (backend, shared) = (self.backend.clone(), self.shared.clone());
        *self.capture.lock().unwrap() = Some(
            std::thread::Builder::new()
                .name("capture".into())
                .spawn(move || capture_thread(backend, shared))
                .expect("spawn capture"),
        );
    }

    pub fn stop(&self) {
        if !self.shared.running.swap(false, Relaxed) {
            return;
        }
        self.shared.stop.store(true, Relaxed);
        if let Some(t) = self.capture.lock().unwrap().take() {
            let _ = t.join();
        }
        for sink in self.shared.sinks.lock().unwrap().values_mut() {
            sink.stop();
        }
        for l in &self.shared.source_level {
            l.store(0, Relaxed);
        }
    }

    pub fn source_id(&self) -> Option<String> {
        self.shared.source_id.lock().unwrap().clone()
    }

    /// Switch the captured device (e.g. the OS default changed). Never mirrors it to itself.
    pub fn set_source(&self, source_id: &str) {
        *self.shared.source_id.lock().unwrap() = Some(source_id.to_string());
        let removed = self.shared.sinks.lock().unwrap().remove(source_id);
        if let Some(mut s) = removed {
            s.stop();
        }
    }

    pub fn add_output(&self, device: DeviceInfo, settings: Arc<OutputSettings>) {
        if self.source_id().as_deref() == Some(device.id.as_str()) {
            return;
        }
        let mut sinks = self.shared.sinks.lock().unwrap();
        if sinks.contains_key(&device.id) {
            return;
        }
        let mut sink = Sink {
            device: device.clone(),
            settings,
            queue: Arc::new(Mutex::new(VecDeque::with_capacity(48_000))),
            stats: Arc::new(SinkStats::default()),
            stop: Arc::new(AtomicBool::new(false)),
            thread: None,
        };
        if self.is_running() {
            sink.start(self.backend.clone(), self.cfg);
        }
        sinks.insert(device.id, sink);
    }

    pub fn remove_output(&self, device_id: &str) {
        let removed = self.shared.sinks.lock().unwrap().remove(device_id);
        if let Some(mut s) = removed {
            s.stop();
        }
    }

    /// Make the set of outputs equal `wanted` (minus the source device).
    pub fn sync_outputs(&self, wanted: Vec<(DeviceInfo, Arc<OutputSettings>)>) {
        let src = self.source_id();
        let wanted_ids: Vec<&str> = wanted.iter().map(|(d, _)| d.id.as_str()).collect();
        let current: Vec<String> = self.shared.sinks.lock().unwrap().keys().cloned().collect();
        for id in current {
            if !wanted_ids.contains(&id.as_str()) || src.as_deref() == Some(id.as_str()) {
                self.remove_output(&id);
            }
        }
        for (dev, settings) in wanted {
            self.add_output(dev, settings);
        }
    }

    pub fn outputs(&self) -> Vec<OutputStatus> {
        self.shared.sinks.lock().unwrap().values().map(Sink::status).collect()
    }

    pub fn output(&self, id: &str) -> Option<OutputStatus> {
        self.shared.sinks.lock().unwrap().get(id).map(Sink::status)
    }

    pub fn source_levels(&self) -> [f32; 2] {
        [0, 1].map(|c| f32::from_bits(self.shared.source_level[c].load(Relaxed)))
    }

    pub fn capture_error(&self) -> Option<String> {
        self.shared.capture_error.lock().unwrap().clone()
    }

    pub fn frames_captured(&self) -> u64 {
        self.shared.frames_captured.load(Relaxed)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

fn capture_thread(backend: Arc<dyn Backend>, shared: Arc<Shared>) {
    backend.thread_init();
    let mut buf: Vec<Frame> = Vec::with_capacity(8192);
    let mut meter = LevelMeter::default();
    while !shared.stop.load(Relaxed) {
        let Some(source) = shared.source_id.lock().unwrap().clone() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let mut stream = match backend.open_capture(&source) {
            Ok(s) => s,
            Err(e) => {
                log::warn!("capture from {source} failed: {e:#}");
                *shared.capture_error.lock().unwrap() = Some(short_error(&e));
                pause_unless_stopped(&shared.stop, RETRY);
                continue;
            }
        };
        *shared.capture_error.lock().unwrap() = None;
        while !shared.stop.load(Relaxed) && shared.source_id.lock().unwrap().as_deref() == Some(source.as_str()) {
            buf.clear();
            if let Err(e) = stream.read(&mut buf, 100) {
                log::warn!("capture read failed: {e:#}");
                *shared.capture_error.lock().unwrap() = Some(short_error(&e));
                pause_unless_stopped(&shared.stop, Duration::from_millis(300));
                break; // reopen
            }
            let lv = if buf.is_empty() {
                // silence: let the meter fall
                meter.levels.map(|l| l * 0.82)
            } else {
                meter.update(&buf)
            };
            meter.levels = lv;
            for c in 0..2 {
                shared.source_level[c].store(lv[c].to_bits(), Relaxed);
            }
            if buf.is_empty() {
                continue;
            }
            shared.frames_captured.fetch_add(buf.len() as u64, Relaxed);
            let sinks = shared.sinks.lock().unwrap();
            for sink in sinks.values() {
                sink.queue.lock().unwrap().extend(buf.iter().copied());
            }
        }
    }
}

/// Play a short chime on every device at once. Returns (device id, error) per device.
pub fn play_test_tone(backend: Arc<dyn Backend>, devices: &[DeviceInfo]) -> Vec<(String, Option<String>)> {
    let tone = Arc::new(test_tone(SAMPLE_RATE));
    let handles: Vec<_> = devices
        .iter()
        .map(|d| {
            let (backend, tone, id) = (backend.clone(), tone.clone(), d.id.clone());
            std::thread::spawn(move || {
                backend.thread_init();
                let r = (|| -> anyhow::Result<()> {
                    let mut s = backend.open_render(&id, 50.0)?;
                    let mut pos = 0;
                    while pos < tone.len() {
                        s.wait(200)?;
                        let n = s.writable_frames()?.min(tone.len() - pos);
                        s.write(&tone[pos..pos + n])?;
                        pos += n;
                    }
                    std::thread::sleep(Duration::from_millis(80)); // let the buffer drain
                    Ok(())
                })();
                (id, r.err().map(|e| short_error(&e)))
            })
        })
        .collect();
    handles
        .into_iter()
        .map(|h| h.join().unwrap_or_else(|_| (String::new(), Some("panicked".into()))))
        .collect()
}

pub fn short_error(e: &anyhow::Error) -> String {
    let s = format!("{e:#}");
    s.lines().next().unwrap_or("error").chars().take(160).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{CaptureStream, VolumeControl};
    use std::time::Instant;

    /// A sound card whose capture never opens.
    struct BrokenCapture;

    impl Backend for BrokenCapture {
        fn list_outputs(&self) -> anyhow::Result<Vec<DeviceInfo>> {
            Ok(Vec::new())
        }
        fn open_capture(&self, _: &str) -> anyhow::Result<Box<dyn CaptureStream>> {
            anyhow::bail!("device unplugged")
        }
        fn open_render(&self, _: &str, _: f64) -> anyhow::Result<Box<dyn RenderStream>> {
            anyhow::bail!("device unplugged")
        }
        fn volume_control(&self, _: &str) -> Option<Box<dyn VolumeControl>> {
            None
        }
        fn thread_init(&self) {}
        fn supports_loopback(&self) -> bool {
            true
        }
    }

    #[test]
    fn stop_is_quick_while_capture_is_retrying() {
        let engine = Engine::new(Arc::new(BrokenCapture), EngineConfig::default());
        engine.start("source");
        let t = Instant::now();
        while engine.capture_error().is_none() {
            assert!(t.elapsed() < Duration::from_secs(5), "capture never reported its error");
            std::thread::sleep(Duration::from_millis(5));
        }
        let t = Instant::now();
        engine.stop(); // the UI thread waits here when the user presses Pause
        assert!(t.elapsed() < Duration::from_millis(500), "stop took {:?}", t.elapsed());
    }
}
