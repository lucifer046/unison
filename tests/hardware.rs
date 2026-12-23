//! End-to-end tests on the real sound card. Need 2+ output devices; skip otherwise.
//! They play quiet audio, and take turns (a lock) because they share devices.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use unison_audio::backend::{Backend, SAMPLE_RATE, default_backend};
use unison_audio::devices::DeviceInfo;
use unison_audio::engine::{Engine, OutputSettings, SinkState, play_test_tone};

static HW: Mutex<()> = Mutex::new(());

struct Rig {
    _lock: MutexGuard<'static, ()>,
    backend: Arc<dyn Backend>,
    source: DeviceInfo,
    outputs: Vec<DeviceInfo>,
}

fn rig() -> Option<Rig> {
    let lock = HW.lock().unwrap_or_else(|e| e.into_inner());
    let backend = default_backend().ok()?;
    backend.thread_init();
    let devices = backend.list_outputs().ok()?;
    let source = devices.iter().find(|d| d.is_default)?.clone();
    let outputs: Vec<_> = devices.into_iter().filter(|d| !d.is_default).collect();
    if outputs.is_empty() {
        eprintln!("SKIP: needs 2+ output devices");
        return None;
    }
    Some(Rig {
        _lock: lock,
        backend,
        source,
        outputs,
    })
}

/// Plays a quiet tone on the source so loopback has data.
struct SourceTone {
    stop: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl SourceTone {
    fn start(backend: Arc<dyn Backend>, id: String) -> Self {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let s2 = stop.clone();
        let thread = std::thread::spawn(move || {
            backend.thread_init();
            let mut r = backend.open_render(&id, 30.0).expect("open source");
            let mut ph = 0.0f64;
            let mut buf = vec![[0.0f32; 2]; 8192];
            while !s2.load(std::sync::atomic::Ordering::Relaxed) {
                r.wait(100).unwrap();
                let n = r.writable_frames().unwrap().min(buf.len());
                for f in &mut buf[..n] {
                    ph += 330.0 / SAMPLE_RATE as f64;
                    let v = (ph * std::f64::consts::TAU).sin() as f32 * 0.02;
                    *f = [v, v];
                }
                r.write(&buf[..n]).unwrap();
            }
        });
        std::thread::sleep(Duration::from_millis(200));
        Self {
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for SourceTone {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Amplitude of the 330 Hz test tone (Goertzel), ignoring whatever else is playing.
fn tone_amplitude(buf: &[[f32; 2]]) -> f64 {
    let w = std::f64::consts::TAU * 330.0 / SAMPLE_RATE as f64;
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for f in buf {
        let s0 = f[0] as f64 + 2.0 * w.cos() * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    let power = s1 * s1 + s2 * s2 - 2.0 * w.cos() * s1 * s2;
    2.0 * power.sqrt() / buf.len() as f64
}

fn quiet() -> Arc<OutputSettings> {
    OutputSettings::new(0.05, 0)
}

fn wait_playing(engine: &Engine, id: &str) {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(3) {
        if engine.output(id).is_some_and(|o| o.state == SinkState::Playing) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("output never started: {:?}", engine.output(id));
}

/// Virtual PulseAudio outputs take up to 2 s to deliver their first sound.
fn wait_sound(engine: &Engine, id: &str) {
    let t = Instant::now();
    while engine.output(id).is_none_or(|o| o.level == 0.0) {
        assert!(t.elapsed() < Duration::from_secs(4), "no sound arrived");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn every_output_plays_full_rate_without_glitches() {
    let Some(r) = rig() else { return };
    let _tone = SourceTone::start(r.backend.clone(), r.source.id.clone());
    let engine = Engine::new(r.backend.clone(), r.backend.engine_config());
    for d in &r.outputs {
        engine.add_output(d.clone(), quiet());
    }
    engine.start(&r.source.id);
    for d in &r.outputs {
        wait_playing(&engine, &d.id);
        wait_sound(&engine, &d.id);
    }
    std::thread::sleep(Duration::from_millis(500)); // settle
    let before: Vec<_> = engine.outputs();
    let t = Instant::now();
    std::thread::sleep(Duration::from_secs(4));
    let secs = t.elapsed().as_secs_f64();
    for o in engine.outputs() {
        let b = before.iter().find(|b| b.id == o.id).unwrap();
        let rate = (o.frames_played - b.frames_played) as f64 / secs;
        let under = o.underruns - b.underruns;
        let dropped = o.frames_dropped - b.frames_dropped;
        let gaps = o.gaps - b.gaps;
        eprintln!(
            "{}: {rate:.0} f/s, underruns {under}, gaps {gaps}, dropped {dropped}, drift {} ppm, queue {:.1} ms",
            o.name, o.drift_ppm, o.queue_ms
        );
        assert!(
            (rate - 48_000.0).abs() < 1_500.0,
            "{} played {rate:.0} frames/s",
            o.name
        );
        assert_eq!(under, 0, "{} underran", o.name);
        assert_eq!(dropped, 0, "{} dropped audio", o.name);
        assert_eq!(gaps, 0, "{} had gaps in the sound", o.name);
        assert!(o.level > 0.0, "{} meter shows no signal", o.name);
    }
    assert!(engine.capture_error().is_none());
    engine.stop();
}

#[test]
fn queue_stays_locked_near_target() {
    let Some(r) = rig() else { return };
    let _tone = SourceTone::start(r.backend.clone(), r.source.id.clone());
    let cfg = r.backend.engine_config();
    let engine = Engine::new(r.backend.clone(), cfg);
    let out = r.outputs[0].clone();
    engine.add_output(out.clone(), quiet());
    engine.start(&r.source.id);
    wait_playing(&engine, &out.id);
    std::thread::sleep(Duration::from_secs(2));
    let mut worst: f64 = 0.0;
    for _ in 0..30 {
        let o = engine.output(&out.id).unwrap();
        worst = worst.max(o.queue_ms);
        std::thread::sleep(Duration::from_millis(100));
    }
    eprintln!("worst queue {worst:.1} ms (target {} ms)", cfg.target_queue_ms);
    assert!(worst < cfg.target_queue_ms + 25.0, "queue grew to {worst:.1} ms");
    engine.stop();
}

#[test]
fn settings_change_live_and_outputs_add_remove() {
    let Some(r) = rig() else { return };
    let _tone = SourceTone::start(r.backend.clone(), r.source.id.clone());
    let engine = Engine::new(r.backend.clone(), r.backend.engine_config());
    engine.start(&r.source.id);
    let out = r.outputs[0].clone();
    let settings = quiet();
    engine.add_output(out.clone(), settings.clone());
    wait_playing(&engine, &out.id);
    wait_sound(&engine, &out.id);
    settings.set_muted(true);
    std::thread::sleep(Duration::from_millis(600));
    assert!(engine.output(&out.id).unwrap().level < 0.01, "mute did not silence");
    settings.set_muted(false);
    settings.set_delay_ms(120);
    std::thread::sleep(Duration::from_millis(400));
    let o = engine.output(&out.id).unwrap();
    assert_eq!(o.state, SinkState::Playing);
    engine.remove_output(&out.id);
    assert!(engine.output(&out.id).is_none());
    engine.add_output(out.clone(), settings);
    wait_playing(&engine, &out.id);
    engine.stop();
    assert!(!engine.is_running());
}

#[test]
fn source_is_never_mirrored_to_itself() {
    let Some(r) = rig() else { return };
    let engine = Engine::new(r.backend.clone(), r.backend.engine_config());
    engine.add_output(r.source.clone(), quiet());
    engine.start(&r.source.id);
    assert!(engine.output(&r.source.id).is_none());
    // switching source to a mirrored device drops that sink
    let out = r.outputs[0].clone();
    engine.add_output(out.clone(), quiet());
    engine.set_source(&out.id);
    assert!(engine.output(&out.id).is_none());
    engine.stop();
}

#[test]
fn test_tone_plays_on_every_device() {
    let Some(r) = rig() else { return };
    let mut all = vec![r.source.clone()];
    all.extend(r.outputs.iter().cloned());
    for (id, err) in play_test_tone(r.backend.clone(), &all) {
        assert!(err.is_none(), "{id}: {err:?}");
    }
}

#[test]
fn os_volume_round_trips_and_does_not_change_capture() {
    let Some(r) = rig() else { return };
    let mut vol = r.backend.volume_control(&r.source.id).expect("volume control");
    let (orig_v, orig_m) = (vol.volume().unwrap(), vol.muted().unwrap());
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _tone = SourceTone::start(r.backend.clone(), r.source.id.clone());
        let mut awake = r.backend.open_capture(&r.source.id).unwrap();
        let (t, mut heard) = (Instant::now(), Vec::new());
        while !heard.iter().any(|f: &[f32; 2]| f[0] != 0.0) && t.elapsed() < Duration::from_secs(4) {
            awake.read(&mut heard, 50).unwrap();
        }
        let measure = || {
            let mut cap = r.backend.open_capture(&r.source.id).unwrap();
            let mut buf = Vec::new();
            let t = Instant::now();
            while t.elapsed() < Duration::from_millis(600) {
                cap.read(&mut buf, 50).unwrap();
            }
            tone_amplitude(&buf[buf.len() / 3..])
        };
        let mut vol = r.backend.volume_control(&r.source.id).unwrap();
        vol.set_volume(0.30).unwrap();
        assert!((vol.volume().unwrap() - 0.30).abs() < 0.02);
        let a = measure();
        vol.set_volume(0.05).unwrap();
        vol.set_muted(true).unwrap();
        for _ in 0..20 {
            // must hold, also when a report from before the change comes in late
            assert!(vol.muted().unwrap());
            std::thread::sleep(Duration::from_millis(5));
        }
        let b = measure();
        eprintln!("330 Hz tone in capture at 30%: {a:.4}, at 5% muted: {b:.4}");
        if !r.backend.capture_ignores_volume() {
            eprintln!("this sound server applies the volume before capture: levels not compared");
            return;
        }
        // Driver effects (e.g. Realtek loudness AGC) change the gain over time, so only
        // check what matters: muting / 5% must not silence the mirrors (mute would be ~0).
        assert!(a > 0.001 && b > 0.5 * a, "OS volume/mute reduced capture: {a} vs {b}");
    }));
    // always restore the user's volume
    let mut vol2 = r.backend.volume_control(&r.source.id).unwrap();
    vol2.set_volume(orig_v).unwrap();
    vol2.set_muted(orig_m).unwrap();
    let _ = vol;
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}
