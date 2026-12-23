//! Thin adapter over the OS audio stack. Everything that touches hardware is here.
//!
//! The engine and UI only use the [`Backend`] trait. Streams are opened *and used*
//! on the thread that called `open_*` (COM objects are not shared across threads).
//!
//! * Windows: WASAPI, event-driven (`windows.rs`).
//! * Linux: PulseAudio protocol, also spoken by PipeWire (`linux.rs`, `routing.rs`).
//! * macOS: CoreAudio has no loopback; needs a virtual device such as BlackHole.

use crate::devices::DeviceInfo;
use crate::dsp::Frame;
use crate::engine::EngineConfig;
use anyhow::Result;
use std::sync::Arc;

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "linux")]
pub mod routing;
#[cfg(windows)]
pub mod windows;

/// Every stream runs at this rate in stereo float; the OS converts per device.
pub const SAMPLE_RATE: u32 = 48_000;

pub trait CaptureStream {
    /// Wait up to `timeout_ms` for audio and append everything available to `out`.
    /// No data within the timeout is not an error (loopback is silent while
    /// nothing plays).
    fn read(&mut self, out: &mut Vec<Frame>, timeout_ms: u32) -> Result<()>;
}

pub trait RenderStream {
    /// Size of the device buffer in frames.
    fn buffer_frames(&self) -> usize;
    /// Block until the device wants more data (or the timeout passes).
    fn wait(&mut self, timeout_ms: u32) -> Result<()>;
    /// Frames that fit in the device buffer right now. Never blocks.
    fn writable_frames(&mut self) -> Result<usize>;
    /// Write exactly these frames (must be <= `writable_frames`).
    fn write(&mut self, frames: &[Frame]) -> Result<()>;
}

/// The OS volume / mute of one device (what the system volume mixer shows).
pub trait VolumeControl {
    fn volume(&mut self) -> Result<f32>;
    fn set_volume(&mut self, value: f32) -> Result<()>;
    fn muted(&mut self) -> Result<bool>;
    fn set_muted(&mut self, muted: bool) -> Result<()>;
}

pub trait Backend: Send + Sync {
    fn list_outputs(&self) -> Result<Vec<DeviceInfo>>;
    /// Record what `device_id` is playing (loopback).
    fn open_capture(&self, device_id: &str) -> Result<Box<dyn CaptureStream>>;
    /// Play to `device_id` with roughly `buffer_ms` of device buffer.
    fn open_render(&self, device_id: &str, buffer_ms: f64) -> Result<Box<dyn RenderStream>>;
    /// OS volume for a device, or None where unsupported.
    fn volume_control(&self, device_id: &str) -> Option<Box<dyn VolumeControl>>;
    /// Call once at the start of every thread that opens streams.
    fn thread_init(&self);
    fn supports_loopback(&self) -> bool;
    /// Is the captured sound independent of the source's volume and mute?
    fn capture_ignores_volume(&self) -> bool {
        true
    }
    /// Buffer sizes that suit this OS's audio system.
    fn engine_config(&self) -> EngineConfig {
        EngineConfig::default()
    }
}

pub fn default_backend() -> Result<Arc<dyn Backend>> {
    #[cfg(windows)]
    {
        Ok(Arc::new(windows::WasapiBackend::new()))
    }
    #[cfg(target_os = "linux")]
    {
        Ok(Arc::new(linux::PulseBackend::new()?))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        anyhow::bail!("No audio backend for this OS yet (macOS is next)")
    }
}
