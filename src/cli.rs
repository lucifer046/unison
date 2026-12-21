//! Command-line modes: `--list`, `--test`, `--cli`, `--diag`. No args opens the GUI.

use crate::backend::{Backend, SAMPLE_RATE};
use crate::devices::DeviceInfo;
use crate::engine::{Engine, EngineConfig, OutputSettings, play_test_tone};
use anyhow::{Context, Result, bail};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const HELP: &str = "\
Unison: play your computer's sound on several outputs at once.

USAGE:
  unison                          open the app
  unison --list [--ids]           list output devices (with endpoint ids)
  unison --test [N ...]           play a chime on devices N (default: all)
  unison --cli --outputs 1,3 [--delay 1=120] [--volume 3=80]
                                  mirror the default output to devices 1 and 3
                                  (no --outputs: every other device)
  unison --diag [--seconds S] [--tone]
                                  health check: frames/s, underruns, drift per output
                                  (--tone plays a very quiet tone on the source meanwhile)
";

pub enum Mode {
    Gui,
    Help,
    List {
        ids: bool,
    },
    Test(Vec<usize>),
    Mirror {
        outputs: Vec<usize>,
        delays: Vec<(usize, u32)>,
        volumes: Vec<(usize, u32)>,
    },
    Diag {
        seconds: u64,
        tone: bool,
    },
}

pub fn parse(args: &[String]) -> Result<Mode> {
    let mut it = args.iter().peekable();
    let Some(first) = it.next() else {
        return Ok(Mode::Gui);
    };
    let numbers = |s: &str| -> Result<Vec<usize>> {
        s.split(',')
            .filter(|p| !p.is_empty())
            .map(|p| p.trim().parse().context("bad device number"))
            .collect()
    };
    let pairs = |s: &str| -> Result<(usize, u32)> {
        let (a, b) = s.split_once('=').context("expected N=VALUE")?;
        Ok((a.trim().parse()?, b.trim().parse()?))
    };
    match first.as_str() {
        "-h" | "--help" => Ok(Mode::Help),
        "--list" => Ok(Mode::List {
            ids: it.any(|a| a == "--ids"),
        }),
        "--test" => Ok(Mode::Test(
            it.map(|s| s.parse().context("bad device number"))
                .collect::<Result<_>>()?,
        )),
        "--diag" => {
            let (mut seconds, mut tone) = (10, false);
            while let Some(a) = it.next() {
                match a.as_str() {
                    "--seconds" => seconds = it.next().context("--seconds needs a value")?.parse()?,
                    "--tone" => tone = true,
                    _ => bail!("unknown option {a}"),
                }
            }
            Ok(Mode::Diag { seconds, tone })
        }
        "--cli" => {
            let (mut outputs, mut delays, mut volumes) = (vec![], vec![], vec![]);
            while let Some(a) = it.next() {
                let v = it.next().with_context(|| format!("{a} needs a value"))?;
                match a.as_str() {
                    "--outputs" => outputs = numbers(v)?,
                    "--delay" => delays.push(pairs(v)?),
                    "--volume" => volumes.push(pairs(v)?),
                    _ => bail!("unknown option {a}"),
                }
            }
            Ok(Mode::Mirror {
                outputs,
                delays,
                volumes,
            })
        }
        other => bail!("unknown option {other}\n\n{HELP}"),
    }
}

fn pick(devices: &[DeviceInfo], idx: &[usize]) -> Result<Vec<DeviceInfo>> {
    idx.iter()
        .map(|&i| {
            devices
                .get(i.wrapping_sub(1))
                .cloned()
                .with_context(|| format!("no device {i} (see --list)"))
        })
        .collect()
}

pub fn list(backend: &dyn Backend, ids: bool) -> Result<()> {
    for (i, d) in backend.list_outputs()?.iter().enumerate() {
        let mark = if d.is_default { "  (default, the source)" } else { "" };
        println!("{:>2}. [{}] {}{mark}", i + 1, d.kind.label(), d.name);
        if ids {
            println!("    {}", d.id);
        }
    }
    Ok(())
}

pub fn test(backend: Arc<dyn Backend>, idx: &[usize]) -> Result<()> {
    let devices = backend.list_outputs()?;
    let chosen = if idx.is_empty() {
        devices.clone()
    } else {
        pick(&devices, idx)?
    };
    for (id, err) in play_test_tone(backend, &chosen) {
        let name = devices
            .iter()
            .find(|d| d.id == id)
            .map_or(id.as_str(), |d| d.name.as_str());
        match err {
            None => println!("ok    {name}"),
            Some(e) => println!("FAIL  {name}: {e}"),
        }
    }
    Ok(())
}

pub fn mirror(
    backend: Arc<dyn Backend>,
    outputs: &[usize],
    delays: &[(usize, u32)],
    volumes: &[(usize, u32)],
) -> Result<()> {
    let devices = backend.list_outputs()?;
    let source = devices
        .iter()
        .find(|d| d.is_default)
        .context("no default output")?
        .clone();
    let engine = Engine::new(backend, EngineConfig::default());
    let all: Vec<usize> = (1..=devices.len()).filter(|&i| !devices[i - 1].is_default).collect();
    let outputs = if outputs.is_empty() { &all[..] } else { outputs };
    for (i, d) in outputs.iter().zip(pick(&devices, outputs)?) {
        let delay = delays.iter().find(|(n, _)| n == i).map_or(0, |p| p.1);
        let vol = volumes.iter().find(|(n, _)| n == i).map_or(100, |p| p.1) as f32 / 100.0;
        println!("mirroring to {} (volume {:.0}%, delay {delay} ms)", d.name, vol * 100.0);
        engine.add_output(d, OutputSettings::new(vol, delay));
    }
    engine.start(&source.id);
    println!("source: {}  (Ctrl+C to stop)", source.name);
    loop {
        std::thread::sleep(Duration::from_secs(1));
        if let Some(e) = engine.capture_error() {
            println!("capture: {e}");
        }
        for o in engine.outputs() {
            if let Some(e) = o.error {
                println!("{}: {e}", o.name);
            }
        }
    }
}

/// Mirror to every non-default output and print per-second health.
pub fn diag(backend: Arc<dyn Backend>, seconds: u64, tone: bool) -> Result<bool> {
    let devices = backend.list_outputs()?;
    let source = devices
        .iter()
        .find(|d| d.is_default)
        .context("no default output")?
        .clone();
    let _tone = tone.then(|| QuietTone::start(backend.clone(), source.id.clone()));
    let engine = Engine::new(backend, EngineConfig::default());
    for d in devices.iter().filter(|d| !d.is_default) {
        engine.add_output(d.clone(), OutputSettings::new(0.0, 0)); // silent: health only
    }
    engine.start(&source.id);
    println!(
        "source: {}   (outputs run at volume 0; play some audio for meaningful numbers)",
        source.name
    );
    std::thread::sleep(Duration::from_millis(800));
    let start = engine.outputs();
    let (t0, cap0) = (Instant::now(), engine.frames_captured());
    let mut prev = start.clone();
    let mut t_prev = Instant::now();
    for _ in 0..seconds {
        std::thread::sleep(Duration::from_secs(1));
        let now = engine.outputs();
        let dt = t_prev.elapsed().as_secs_f64();
        t_prev = Instant::now();
        for o in &now {
            let p = prev.iter().find(|p| p.id == o.id).unwrap_or(o);
            println!(
                "  {:<34} {:>6.0} f/s  underruns {:>2}  dropped {:>5}  drift {:>+6} ppm  queue {:>5.1} ms",
                truncate(&o.name, 34),
                (o.frames_played - p.frames_played) as f64 / dt,
                o.underruns - p.underruns,
                o.frames_dropped - p.frames_dropped,
                o.drift_ppm,
                o.queue_ms
            );
        }
        prev = now;
    }
    let secs = t0.elapsed().as_secs_f64();
    let cap_rate = (engine.frames_captured() - cap0) as f64 / secs;
    println!("\nsummary over {secs:.1} s (capture {cap_rate:.0} f/s; 0 means nothing is playing):");
    let mut healthy = true;
    for o in engine.outputs() {
        let s = start.iter().find(|p| p.id == o.id).unwrap_or(&o);
        let rate = (o.frames_played - s.frames_played) as f64 / secs;
        let ok = (rate - SAMPLE_RATE as f64).abs() < 1000.0 && o.underruns == s.underruns && o.error.is_none();
        healthy &= ok;
        println!(
            "  {} {:<34} {:>6.0} f/s  underruns {}  dropped {}{}",
            if ok { "OK  " } else { "FAIL" },
            truncate(&o.name, 34),
            rate,
            o.underruns - s.underruns,
            o.frames_dropped - s.frames_dropped,
            o.error.map(|e| format!("  error: {e}")).unwrap_or_default()
        );
    }
    engine.stop();
    Ok(healthy)
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n - 1).collect::<String>() + "…"
    }
}

/// A barely audible 330 Hz tone on one device, so loopback has something to capture.
struct QuietTone {
    stop: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl QuietTone {
    fn start(backend: Arc<dyn Backend>, id: String) -> Self {
        use std::sync::atomic::Ordering::Relaxed;
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let s2 = stop.clone();
        let thread = std::thread::spawn(move || {
            backend.thread_init();
            let Ok(mut r) = backend.open_render(&id, 30.0) else {
                return;
            };
            let (mut ph, mut buf) = (0.0f64, vec![[0.0f32; 2]; 8192]);
            while !s2.load(Relaxed) {
                if r.wait(100).is_err() {
                    return;
                }
                let n = r.writable_frames().unwrap_or(0).min(buf.len());
                for f in &mut buf[..n] {
                    ph += 330.0 / SAMPLE_RATE as f64;
                    let v = (ph * std::f64::consts::TAU).sin() as f32 * 0.01;
                    *f = [v, v];
                }
                if r.write(&buf[..n]).is_err() {
                    return;
                }
            }
        });
        Self {
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for QuietTone {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
