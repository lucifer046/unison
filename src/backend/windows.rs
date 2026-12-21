//! WASAPI backend (event-driven shared mode, stereo f32 @ 48 kHz with OS conversion).
//!
//! Event-driven means Windows wakes the thread exactly when the device needs data,
//! so there is no sleep-polling (the cause of the Python version's buzzing) and the
//! device buffer can be small.

use super::{Backend, CaptureStream, RenderStream, SAMPLE_RATE, VolumeControl};
use crate::devices::{DeviceInfo, PlatformHints, classify};
use crate::dsp::Frame;
use anyhow::{Context, Result, anyhow};
use wasapi::{
    AudioCaptureClient, AudioClient, AudioRenderClient, DeviceEnumerator, Direction, Handle, SampleType, StreamMode,
    WaveFormat,
};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoInitializeEx};

pub struct WasapiBackend;

impl WasapiBackend {
    pub fn new() -> Self {
        WasapiBackend
    }
}

impl Default for WasapiBackend {
    fn default() -> Self {
        Self::new()
    }
}

fn format() -> WaveFormat {
    WaveFormat::new(32, 32, SampleType::Float, SAMPLE_RATE as usize, 2, None)
}

fn err(e: wasapi::WasapiError) -> anyhow::Error {
    anyhow!("{e}")
}

fn device(id: &str) -> Result<wasapi::Device> {
    DeviceEnumerator::new()
        .map_err(err)?
        .get_device(id)
        .map_err(err)
        .with_context(|| format!("device {id}"))
}

impl Backend for WasapiBackend {
    fn list_outputs(&self) -> Result<Vec<DeviceInfo>> {
        let enumerator = DeviceEnumerator::new().map_err(err)?;
        let default_id = enumerator
            .get_default_device(Direction::Render)
            .and_then(|d| d.get_id())
            .ok();
        let collection = enumerator.get_device_collection(Direction::Render).map_err(err)?;
        let mut out = Vec::new();
        for dev in &collection {
            let dev = dev.map_err(err)?;
            let id = dev.get_id().map_err(err)?;
            let name = dev.get_friendlyname().unwrap_or_else(|_| "Audio output".into());
            let channels = dev.get_device_format().map(|f| f.get_nchannels()).unwrap_or(2);
            let hints = registry_hints(&id);
            out.push(DeviceInfo {
                kind: classify(&name, &id, &hints),
                is_default: default_id.as_deref() == Some(id.as_str()),
                channels,
                name,
                id,
            });
        }
        Ok(out)
    }

    fn open_capture(&self, device_id: &str) -> Result<Box<dyn CaptureStream>> {
        let dev = device(device_id)?;
        let mut client = dev.get_iaudioclient().map_err(err)?;
        let (default_period, _) = client.get_device_period().map_err(err)?;
        let mode = StreamMode::EventsShared {
            autoconvert: true,
            buffer_duration_hns: default_period * 2,
        };
        client
            .initialize_client(&format(), Direction::Capture, mode, None)
            .map_err(err)
            .context("start loopback capture")?;
        let event = client.set_get_eventhandle().map_err(err)?;
        let capture = client.get_audiocaptureclient().map_err(err)?;
        client.start_stream().map_err(err)?;
        Ok(Box::new(WasapiCapture {
            client,
            capture,
            event,
            bytes: vec![0u8; 8 * 48_000],
        }))
    }

    fn open_render(&self, device_id: &str, buffer_ms: f64) -> Result<Box<dyn RenderStream>> {
        let dev = device(device_id)?;
        let mut client = dev.get_iaudioclient().map_err(err)?;
        let (default_period, _) = client.get_device_period().map_err(err)?;
        let wanted = (buffer_ms * 10_000.0) as i64;
        let mode = StreamMode::EventsShared {
            autoconvert: true,
            buffer_duration_hns: wanted.max(default_period),
        };
        client
            .initialize_client(&format(), Direction::Render, mode, None)
            .map_err(err)
            .context("open playback")?;
        let event = client.set_get_eventhandle().map_err(err)?;
        let render = client.get_audiorenderclient().map_err(err)?;
        let buffer_frames = client.get_buffer_size().map_err(err)? as usize;
        client.start_stream().map_err(err)?;
        Ok(Box::new(WasapiRender {
            client,
            render,
            event,
            buffer_frames,
        }))
    }

    fn volume_control(&self, device_id: &str) -> Option<Box<dyn VolumeControl>> {
        match EndpointVolume::new(device_id) {
            Ok(v) => Some(Box::new(v)),
            Err(e) => {
                log::warn!("no volume control for {device_id}: {e:#}");
                None
            }
        }
    }

    fn thread_init(&self) {
        let _ = wasapi::initialize_mta();
    }

    fn supports_loopback(&self) -> bool {
        true
    }
}

struct WasapiCapture {
    client: AudioClient,
    capture: AudioCaptureClient,
    event: Handle,
    bytes: Vec<u8>,
}

impl CaptureStream for WasapiCapture {
    fn read(&mut self, out: &mut Vec<Frame>, timeout_ms: u32) -> Result<()> {
        if self.event.wait_for_event(timeout_ms).is_err() {
            return Ok(()); // silence: loopback delivers no packets while nothing plays
        }
        loop {
            let next = self.capture.get_next_packet_size().map_err(err)?.unwrap_or(0) as usize;
            if next == 0 {
                return Ok(());
            }
            let need = next * 8;
            if self.bytes.len() < need {
                self.bytes.resize(need, 0);
            }
            let (frames, _info) = self.capture.read_from_device(&mut self.bytes[..need]).map_err(err)?;
            let data: &[f32] = bytemuck::cast_slice(&self.bytes[..frames as usize * 8]);
            out.extend(data.as_chunks::<2>().0.iter().map(|c| [c[0], c[1]]));
        }
    }
}

impl Drop for WasapiCapture {
    fn drop(&mut self) {
        let _ = self.client.stop_stream();
    }
}

struct WasapiRender {
    client: AudioClient,
    render: AudioRenderClient,
    event: Handle,
    buffer_frames: usize,
}

impl RenderStream for WasapiRender {
    fn buffer_frames(&self) -> usize {
        self.buffer_frames
    }

    fn wait(&mut self, timeout_ms: u32) -> Result<()> {
        let _ = self.event.wait_for_event(timeout_ms);
        Ok(())
    }

    fn writable_frames(&mut self) -> Result<usize> {
        Ok(self.client.get_available_space_in_frames().map_err(err)? as usize)
    }

    fn write(&mut self, frames: &[Frame]) -> Result<()> {
        let bytes: &[u8] = bytemuck::cast_slice(frames);
        self.render.write_to_device(bytes, None).map_err(err)
    }
}

impl Drop for WasapiRender {
    fn drop(&mut self) {
        let _ = self.client.stop_stream();
    }
}

/// `IAudioEndpointVolume`. Measured on real hardware: changing it (or muting) does
/// NOT change what loopback captures, so the source can be turned down or muted
/// without affecting the mirrored outputs. Windows invalidates the interface when
/// a driver resets the device, so every call reconnects once on failure.
struct EndpointVolume {
    id: String,
    ep: IAudioEndpointVolume,
}

impl EndpointVolume {
    fn new(id: &str) -> Result<Self> {
        // Volume is used from the UI thread; join (or reuse) its apartment.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        Ok(Self {
            id: id.to_string(),
            ep: Self::activate(id)?,
        })
    }

    fn activate(id: &str) -> Result<IAudioEndpointVolume> {
        let dev = device(id)?;
        let ep: IAudioEndpointVolume =
            unsafe { dev.as_immdevice().Activate(CLSCTX_ALL, None) }.context("endpoint volume")?;
        Ok(ep)
    }

    fn call<T>(&mut self, f: impl Fn(&IAudioEndpointVolume) -> windows::core::Result<T>) -> Result<T> {
        match f(&self.ep) {
            Ok(v) => Ok(v),
            Err(_) => {
                self.ep = Self::activate(&self.id)?;
                Ok(f(&self.ep)?)
            }
        }
    }
}

impl VolumeControl for EndpointVolume {
    fn volume(&mut self) -> Result<f32> {
        self.call(|ep| unsafe { ep.GetMasterVolumeLevelScalar() })
    }

    fn set_volume(&mut self, value: f32) -> Result<()> {
        let v = value.clamp(0.0, 1.0);
        self.call(|ep| unsafe { ep.SetMasterVolumeLevelScalar(v, std::ptr::null()) })
    }

    fn muted(&mut self) -> Result<bool> {
        self.call(|ep| unsafe { ep.GetMute() }.map(|b| b.as_bool()))
    }

    fn set_muted(&mut self, muted: bool) -> Result<()> {
        self.call(|ep| unsafe { ep.SetMute(muted, std::ptr::null()) })
    }
}

// ------------------------------------------------------------------------ registry hints

const MMDEV_RENDER: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render";
const PKEY_ENUMERATOR: &str = "{a45c254e-df1c-4efd-8020-67d146a850e0},24";
const PKEY_FORM_FACTOR: &str = "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},0";

/// Bus driver + form factor for an endpoint id like `{0.0.0.00000000}.{guid}`.
fn registry_hints(device_id: &str) -> PlatformHints {
    let Some((_, guid)) = device_id.split_once("}.") else {
        return PlatformHints::default();
    };
    let hklm = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE);
    let Ok(key) = hklm.open_subkey(format!(r"{MMDEV_RENDER}\{guid}\Properties")) else {
        return PlatformHints::default();
    };
    PlatformHints {
        enumerator: key.get_value::<String, _>(PKEY_ENUMERATOR).ok(),
        form_factor: key.get_value::<u32, _>(PKEY_FORM_FACTOR).ok(),
    }
}
