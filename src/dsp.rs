//! Real-time audio helpers. Everything works on stereo `Frame`s at the engine rate.
//!
//! Rules (see CLAUDE.md): no allocation in steady state on the audio path, no locks,
//! no syscalls. These types are owned by exactly one audio thread.

use std::collections::VecDeque;

pub type Frame = [f32; 2];

pub fn ms_to_frames(ms: f64, samplerate: u32) -> usize {
    (ms.max(0.0) * samplerate as f64 / 1000.0).round() as usize
}

/// FIFO delay. Changing the delay takes effect immediately: growing it inserts
/// silence, shrinking it skips audio. The stream never restarts from silence.
pub struct DelayLine {
    buf: VecDeque<Frame>,
    target: usize,
}

impl DelayLine {
    pub fn new(delay_frames: usize) -> Self {
        let mut buf = VecDeque::with_capacity(48_000);
        buf.resize(delay_frames, [0.0; 2]);
        Self {
            buf,
            target: delay_frames,
        }
    }

    pub fn delay_frames(&self) -> usize {
        self.target
    }

    pub fn set_delay_frames(&mut self, frames: usize) {
        self.target = frames;
    }

    /// Delay `block` in place.
    pub fn process(&mut self, block: &mut [Frame]) {
        if self.target == 0 && self.buf.is_empty() {
            return;
        }
        while self.buf.len() < self.target {
            self.buf.push_front([0.0; 2]);
        }
        if self.buf.len() > self.target {
            let extra = self.buf.len() - self.target;
            self.buf.drain(..extra);
        }
        for f in block.iter_mut() {
            self.buf.push_back(*f);
            *f = self.buf.pop_front().unwrap_or([0.0; 2]);
        }
    }
}

/// Gain that glides linearly across one block when it changes (no zipper noise).
pub struct GainRamp {
    current: f32,
}

impl GainRamp {
    pub fn new(gain: f32) -> Self {
        Self { current: gain }
    }

    pub fn process(&mut self, block: &mut [Frame], target: f32) {
        if block.is_empty() {
            return;
        }
        if (target - self.current).abs() < 1e-6 {
            if (target - 1.0).abs() > 1e-6 {
                for f in block.iter_mut() {
                    f[0] *= target;
                    f[1] *= target;
                }
            }
            self.current = target;
            return;
        }
        let n = block.len() as f32;
        for (i, f) in block.iter_mut().enumerate() {
            let g = self.current + (target - self.current) * (i as f32 + 1.0) / n;
            f[0] *= g;
            f[1] *= g;
        }
        self.current = target;
    }
}

pub fn clip(block: &mut [Frame]) {
    for f in block.iter_mut() {
        f[0] = f[0].clamp(-1.0, 1.0);
        f[1] = f[1].clamp(-1.0, 1.0);
    }
}

/// Fast-attack / slow-release level for UI meters (roughly 0..1).
pub struct LevelMeter {
    pub levels: [f32; 2],
    release: f32,
    boost: f32,
}

impl Default for LevelMeter {
    fn default() -> Self {
        Self {
            levels: [0.0; 2],
            release: 0.82,
            boost: 2.5,
        }
    }
}

impl LevelMeter {
    pub fn with(release: f32, boost: f32) -> Self {
        Self {
            levels: [0.0; 2],
            release,
            boost,
        }
    }

    pub fn update(&mut self, block: &[Frame]) -> [f32; 2] {
        if block.is_empty() {
            return self.levels;
        }
        let (mut l, mut r) = (0.0f64, 0.0f64);
        for f in block {
            l += (f[0] as f64).powi(2);
            r += (f[1] as f64).powi(2);
        }
        let n = block.len() as f64;
        let cur = [(l / n).sqrt() as f32 * self.boost, (r / n).sqrt() as f32 * self.boost];
        for c in 0..2 {
            self.levels[c] = cur[c].max(self.levels[c] * self.release);
        }
        self.levels
    }

    pub fn reset(&mut self) {
        self.levels = [0.0; 2];
    }
}

/// A soft two-note chime (E5 then A5) with bell-like decay, plus trailing silence.
pub fn test_tone(samplerate: u32) -> Vec<Frame> {
    let duration = 0.6;
    let n = (samplerate as f64 * duration) as usize;
    let tail = samplerate as usize / 5;
    let mut out = vec![[0.0f32; 2]; n + tail];
    for (i, f) in out.iter_mut().take(n).enumerate() {
        let t = i as f64 / samplerate as f64;
        let mut v = 0.0;
        for (start, freq) in [(0.0, 659.25), (duration / 2.0 * 0.6, 880.0)] {
            if t >= start {
                let local = t - start;
                let env = (-6.0 * local / duration).exp();
                let attack = (local / 0.005).min(1.0);
                v += 0.18 * env * attack * (2.0 * std::f64::consts::PI * freq * local).sin();
            }
        }
        *f = [v as f32; 2];
    }
    out
}

// ------------------------------------------------------------------------ drift compensation

/// Pulls frames from a queue at an adjustable rate (cubic Hermite interpolation).
///
/// `ratio` = input frames consumed per output frame. 1.0 is a bit-exact passthrough;
/// 1.001 plays 0.1% faster (drains the queue), 0.999 slower (lets it fill).
pub struct VarispeedReader {
    /// buf[0] is the frame *before* the current interpolation interval.
    buf: Vec<Frame>,
    pos: f64,
}

impl Default for VarispeedReader {
    fn default() -> Self {
        Self {
            buf: vec![[0.0; 2]],
            pos: 0.0,
        }
    }
}

impl VarispeedReader {
    /// Frames buffered inside the reader (counted as queue latency by the controller).
    pub fn buffered(&self) -> f64 {
        (self.buf.len() as f64 - 1.0 - self.pos).max(0.0)
    }

    /// Fill `out` from `src`. Returns how many frames were produced (less than
    /// `out.len()` means the queue ran dry; the caller fills the rest with silence).
    pub fn pull(&mut self, src: &mut VecDeque<Frame>, out: &mut [Frame], ratio: f64) -> usize {
        let mut produced = 0;
        for o in out.iter_mut() {
            let i = self.pos.floor() as usize;
            // need buf[i], buf[i+1], buf[i+2], buf[i+3]
            while self.buf.len() < i + 4 {
                match src.pop_front() {
                    Some(f) => self.buf.push(f),
                    None => return self.finish(produced),
                }
            }
            let t = (self.pos - i as f64) as f32;
            let (p0, p1, p2, p3) = (self.buf[i], self.buf[i + 1], self.buf[i + 2], self.buf[i + 3]);
            for c in 0..2 {
                o[c] = hermite(p0[c], p1[c], p2[c], p3[c], t);
            }
            self.pos += ratio;
            produced += 1;
        }
        self.finish(produced)
    }

    fn finish(&mut self, produced: usize) -> usize {
        let consumed = (self.pos.floor() as usize).min(self.buf.len().saturating_sub(1));
        if consumed > 0 {
            self.buf.drain(..consumed);
            self.pos -= consumed as f64;
        }
        produced
    }
}

#[inline]
fn hermite(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let c1 = 0.5 * (p2 - p0);
    let c2 = p0 - 2.5 * p1 + 2.0 * p2 - 0.5 * p3;
    let c3 = 0.5 * (p3 - p0) + 1.5 * (p1 - p2);
    ((c3 * t + c2) * t + c1) * t + p1
}

/// Keeps a queue near a target fill level by nudging the playback rate.
///
/// Two clocks (the source device and an output device) never run at exactly the
/// same speed; without this the gap between devices slowly grows or the queue
/// overflows and audio jumps. A PI controller, critically damped with a ~2 s
/// time constant; correction is capped at +-0.5% (inaudible).
///
/// Loop: d(err)/dt = SR * (drift - correction), correction = KP*err + KI*integral(err).
/// Characteristic s^2 + SR*KP*s + SR*KI: wn = 0.5 rad/s, zeta = 1.
pub struct DriftController {
    target: f64,
    samplerate: f64,
    smoothed: Option<f64>,
    integral: f64,
    pub max_correction: f64,
}

const WN: f64 = 0.5;
const LEVEL_TAU_S: f64 = 0.15;

impl DriftController {
    pub fn new(target_frames: usize, samplerate: u32) -> Self {
        Self {
            target: target_frames as f64,
            samplerate: samplerate as f64,
            smoothed: None,
            integral: 0.0,
            max_correction: 0.005,
        }
    }

    pub fn target(&self) -> f64 {
        self.target
    }

    /// Feed the current queue level; returns the ratio to use for the next block.
    pub fn update(&mut self, level: f64, frames_this_block: usize) -> f64 {
        let dt = frames_this_block as f64 / self.samplerate;
        let alpha = (dt / LEVEL_TAU_S).clamp(0.0, 1.0);
        let s = match self.smoothed {
            None => level,
            Some(prev) => prev + alpha * (level - prev),
        };
        self.smoothed = Some(s);
        let kp = 2.0 * WN / self.samplerate;
        let ki = WN * WN / self.samplerate;
        let err = s - self.target;
        let unclamped = kp * err + ki * (self.integral + err * dt);
        // anti-windup: only integrate while not saturated (or when it helps unsaturate)
        if unclamped.abs() < self.max_correction || unclamped.signum() != err.signum() {
            self.integral += err * dt;
        }
        let correction = (kp * err + ki * self.integral).clamp(-self.max_correction, self.max_correction);
        1.0 + correction
    }

    pub fn reset(&mut self) {
        self.smoothed = None;
        self.integral = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(v: &[f32]) -> Vec<Frame> {
        v.iter().map(|&x| [x, x]).collect()
    }
    fn left(b: &[Frame]) -> Vec<f32> {
        b.iter().map(|f| f[0]).collect()
    }

    #[test]
    fn delay_line_delays_and_changes_without_reset() {
        let mut d = DelayLine::new(3);
        let mut b = frames(&[1., 2., 3., 4., 5.]);
        d.process(&mut b);
        assert_eq!(left(&b), [0., 0., 0., 1., 2.]);
        d.set_delay_frames(1);
        let mut b = frames(&[6., 7., 8.]);
        d.process(&mut b);
        assert_eq!(left(&b), [5., 6., 7.]);
        d.set_delay_frames(0);
        let mut b = frames(&[9., 10.]);
        d.process(&mut b);
        assert_eq!(left(&b), [9., 10.]);
    }

    #[test]
    fn gain_ramp_glides_then_holds() {
        let mut g = GainRamp::new(1.0);
        let mut b = frames(&[1.; 5]);
        g.process(&mut b, 0.0);
        assert!(left(&b).windows(2).all(|w| w[1] <= w[0]));
        assert_eq!(b[4][0], 0.0);
        let mut b = frames(&[1.; 2]);
        g.process(&mut b, 0.0);
        assert_eq!(left(&b), [0., 0.]);
    }

    #[test]
    fn meter_attack_and_release() {
        let mut m = LevelMeter::with(0.5, 1.0);
        assert!((m.update(&frames(&[1., 1., 1.]))[0] - 1.0).abs() < 1e-6);
        assert!((m.update(&frames(&[0., 0., 0.]))[0] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn varispeed_at_unity_is_exact_passthrough() {
        let src_data: Vec<f32> = (0..100).map(|i| (i as f32 * 0.37).sin()).collect();
        let mut src: VecDeque<Frame> = frames(&src_data).into();
        let mut r = VarispeedReader::default();
        let mut out = vec![[0.0; 2]; 90];
        assert_eq!(r.pull(&mut src, &mut out, 1.0), 90);
        for i in 0..90 {
            assert!((out[i][0] - src_data[i]).abs() < 1e-6, "frame {i}");
        }
    }

    #[test]
    fn varispeed_consumes_at_the_requested_rate() {
        let mut src: VecDeque<Frame> = vec![[0.1; 2]; 20_000].into();
        let mut r = VarispeedReader::default();
        let mut out = vec![[0.0; 2]; 10_000];
        r.pull(&mut src, &mut out, 1.01);
        let consumed = 20_000.0 - src.len() as f64 - r.buffered();
        assert!((consumed - 10_100.0).abs() < 5.0, "consumed {consumed}");
    }

    #[test]
    fn varispeed_reports_underrun() {
        let mut src: VecDeque<Frame> = vec![[0.1; 2]; 10].into();
        let mut r = VarispeedReader::default();
        let mut out = vec![[0.0; 2]; 50];
        assert!(r.pull(&mut src, &mut out, 1.0) < 50);
    }

    /// Simulate a source clock 300 ppm faster than the output for 10 minutes:
    /// the queue must stay near the target instead of growing without bound.
    #[test]
    fn drift_controller_locks_two_clocks() {
        let target = 960;
        let mut ctl = DriftController::new(target, 48_000);
        let mut q: VecDeque<Frame> = VecDeque::new();
        let mut reader = VarispeedReader::default();
        let mut out = vec![[0.0; 2]; 480];
        let mut produced_acc = 0.0f64;
        let mut worst_late = 0.0f64;
        let mut ratio_sum = 0.0;
        let mut ratio_n = 0.0;
        for step in 0..(48_000 * 600 / 480) {
            produced_acc += 480.0 * 1.0003;
            while produced_acc >= 1.0 {
                q.push_back([0.2; 2]);
                produced_acc -= 1.0;
            }
            let level = q.len() as f64 + reader.buffered();
            let ratio = ctl.update(level, out.len());
            reader.pull(&mut q, &mut out, ratio);
            if step > 48_000 * 30 / 480 {
                worst_late = worst_late.max((level - target as f64).abs());
                ratio_sum += ratio;
                ratio_n += 1.0;
            }
        }
        // queue level includes the one-block sawtooth of the simulation (480 frames)
        assert!(worst_late < 520.0, "queue wandered {worst_late} frames from target");
        let ppm = (ratio_sum / ratio_n - 1.0) * 1e6;
        assert!(
            (ppm - 300.0).abs() < 20.0,
            "settled at {ppm:.0} ppm, clock offset is 300"
        );
    }

    /// Same clocks, start with an overfull queue: must settle without big overshoot.
    #[test]
    fn drift_controller_settles_without_ringing() {
        let target = 720;
        let mut ctl = DriftController::new(target, 48_000);
        let mut level = 2000.0f64;
        let mut min_level = f64::MAX;
        for _ in 0..(48_000 * 20 / 480) {
            let ratio = ctl.update(level, 480);
            level -= 480.0 * (ratio - 1.0);
            min_level = min_level.min(level);
        }
        assert!((level - target as f64).abs() < 15.0, "ended at {level:.0}");
        assert!(min_level > target as f64 - 150.0, "overshot to {min_level:.0}");
    }

    #[test]
    fn test_tone_is_quiet() {
        let t = test_tone(8000);
        assert!(t.iter().all(|f| f[0].abs() < 0.5));
        assert!(t.len() > 4800);
    }
}
