"""Thin adapter over the OS audio stack.

Everything that touches real hardware goes through an ``AudioBackend``.
The engine and GUI only use this interface (tests run it against the real
sound card; ``tools/demo_backend.py`` fakes devices for UI screenshots).

``SoundcardBackend`` uses the ``soundcard`` package:
  * Windows -> WASAPI (loopback supported)
  * Linux   -> PulseAudio / PipeWire-pulse (loopback via ``<sink>.monitor``)
  * macOS   -> CoreAudio (no loopback: needs a virtual device such as BlackHole)
"""

from __future__ import annotations

import logging
import sys
import warnings
from contextlib import AbstractContextManager, contextmanager
from typing import Protocol

import numpy as np

from .devices import DeviceInfo, classify, platform_hints

log = logging.getLogger(__name__)


class Recorder(Protocol):
    def record(self, numframes: int) -> np.ndarray: ...


class Player(Protocol):
    buffer_frames: int  # size of the device buffer (0 if unknown)

    def play(self, data: np.ndarray) -> None: ...

    def writable_frames(self) -> int | None:
        """Frames that fit in the device buffer right now, or None if unknown."""


class VolumeControl(Protocol):
    """The OS volume/mute of one output device (what the system volume mixer shows)."""

    def volume(self) -> float: ...  # 0.0 .. 1.0

    def set_volume(self, value: float) -> None: ...

    def muted(self) -> bool: ...

    def set_muted(self, muted: bool) -> None: ...


class AudioBackend(Protocol):
    name: str
    supports_loopback: bool

    def list_outputs(self) -> list[DeviceInfo]: ...

    def open_loopback(
        self, device_id: str, samplerate: int, channels: int, blocksize: int
    ) -> AbstractContextManager[Recorder]: ...

    def open_player(
        self, device_id: str, samplerate: int, channels: int, blocksize: int
    ) -> AbstractContextManager[Player]: ...

    def thread_init(self) -> None:
        """Call once at the start of every worker thread that touches audio."""

    def volume_control(self, device_id: str) -> VolumeControl | None:
        """OS volume for a device, or None where unsupported. Use from the GUI thread."""


class BackendUnavailable(RuntimeError):
    """Raised when a feature (e.g. loopback) is not available on this OS."""


class SoundcardBackend:
    name = "soundcard"

    def __init__(self) -> None:
        import soundcard as sc

        self._sc = sc
        # soundcard warns on every capture glitch; that floods the console.
        warnings.filterwarnings("ignore", message="data discontinuity")
        self.supports_loopback = sys.platform != "darwin"

    # ---------------------------------------------------------------- discovery
    def list_outputs(self) -> list[DeviceInfo]:
        sc = self._sc
        try:
            default_id = str(sc.default_speaker().id)
        except Exception:  # no default device
            default_id = None
        devices = []
        for spk in sc.all_speakers():
            dev_id = str(spk.id)
            devices.append(
                DeviceInfo(
                    id=dev_id,
                    name=spk.name,
                    kind=classify(spk.name, dev_id, platform_hints(dev_id)),
                    channels=max(1, int(getattr(spk, "channels", 2) or 2)),
                    is_default=dev_id == default_id,
                )
            )
        return devices

    # ---------------------------------------------------------------- streams
    def open_loopback(self, device_id: str, samplerate: int, channels: int, blocksize: int):
        if not self.supports_loopback:
            raise BackendUnavailable(
                "macOS cannot record system audio directly. Install a virtual device "
                "(e.g. BlackHole) and make it the default output."
            )
        mic = self._find_loopback(device_id)
        return mic.recorder(samplerate=samplerate, channels=channels, blocksize=blocksize)

    def _find_loopback(self, device_id: str):
        sc = self._sc
        candidates = [device_id]
        if sys.platform.startswith("linux"):
            candidates.insert(0, f"{device_id}.monitor")
        for cand in candidates:
            for mic in sc.all_microphones(include_loopback=True):
                if getattr(mic, "isloopback", False) and str(mic.id) == cand:
                    return mic
        raise BackendUnavailable(f"No loopback capture available for device {device_id!r}")

    @contextmanager
    def open_player(self, device_id: str, samplerate: int, channels: int, blocksize: int):
        spk = self._sc.get_speaker(device_id)
        with spk.player(samplerate=samplerate, channels=channels, blocksize=blocksize) as raw:
            yield _SoundcardPlayer(raw)

    def thread_init(self) -> None:
        if sys.platform == "win32":
            _co_initialize_mta()

    def volume_control(self, device_id: str) -> VolumeControl | None:
        if sys.platform != "win32":
            return None  # TODO Linux: pactl set-sink-volume / set-sink-mute
        try:
            return _WindowsVolume(device_id)
        except Exception as exc:  # pycaw missing, device gone, COM refused
            log.warning("No volume control for %s: %s", device_id, exc)
            return None


class _SoundcardPlayer:
    """Adds non-blocking buffer queries to a soundcard player.

    On Windows (WASAPI) we can ask how full the device buffer is; elsewhere
    ``writable_frames`` returns None and the engine falls back to blocking writes.
    """

    def __init__(self, raw) -> None:  # noqa: ANN001
        self._raw = raw
        self.buffer_frames = int(getattr(raw, "buffersize", 0) or 0)

    def play(self, data: np.ndarray) -> None:
        self._raw.play(data)

    def writable_frames(self) -> int | None:
        if not self.buffer_frames:
            return None
        try:
            return self.buffer_frames - int(self._raw.currentpadding)
        except (AttributeError, RuntimeError):
            return None


class _WindowsVolume:
    """IAudioEndpointVolume via pycaw. Measured: changing it (or muting) does NOT
    change what loopback captures, so the source device can be turned down or muted
    without affecting the mirrored outputs."""

    def __init__(self, device_id: str) -> None:
        self.device_id = device_id
        self._ep = self._activate()

    def _activate(self):  # noqa: ANN202
        from ctypes import POINTER, cast

        _match_comtypes_apartment()
        from comtypes import CLSCTX_ALL
        from pycaw.pycaw import AudioUtilities, IAudioEndpointVolume

        device = AudioUtilities.GetDeviceEnumerator().GetDevice(self.device_id)
        iface = device.Activate(IAudioEndpointVolume._iid_, CLSCTX_ALL, None)
        return cast(iface, POINTER(IAudioEndpointVolume))

    def _call(self, name: str, *args):  # noqa: ANN202
        """Windows invalidates endpoint interfaces when a driver resets the device
        (jack re-detection, Bluetooth reconnect). Reconnect once and retry."""
        try:
            return getattr(self._ep, name)(*args)
        except Exception:  # comtypes COMError, e.g. AUDCLNT_E_DEVICE_INVALIDATED
            self._ep = self._activate()
            return getattr(self._ep, name)(*args)

    def volume(self) -> float:
        return float(self._call("GetMasterVolumeLevelScalar"))

    def set_volume(self, value: float) -> None:
        self._call("SetMasterVolumeLevelScalar", min(1.0, max(0.0, float(value))), None)

    def muted(self) -> bool:
        return bool(self._call("GetMute"))

    def set_muted(self, muted: bool) -> None:
        self._call("SetMute", int(bool(muted)), None)


def _match_comtypes_apartment() -> None:
    """comtypes calls CoInitializeEx on import with ``sys.coinit_flags`` (STA by default).
    If this thread is already MTA (soundcard did that) the import fails, so match it."""
    if "comtypes" in sys.modules or hasattr(sys, "coinit_flags"):
        return
    import ctypes

    apt_type, qualifier = ctypes.c_int(), ctypes.c_int()
    hr = ctypes.windll.ole32.CoGetApartmentType(ctypes.byref(apt_type), ctypes.byref(qualifier))
    APTTYPE_MTA = 1
    sys.coinit_flags = 0 if hr == 0 and apt_type.value == APTTYPE_MTA else 2  # MTA / STA


def _co_initialize_mta() -> None:
    """WASAPI needs COM on each thread. Qt makes the GUI thread STA, so worker
    threads join the multithreaded apartment explicitly."""
    import ctypes

    try:
        ctypes.windll.ole32.CoInitializeEx(None, 0x0)  # COINIT_MULTITHREADED
    except OSError as exc:  # pragma: no cover - Windows only
        log.debug("CoInitializeEx failed: %s", exc)


def default_backend() -> AudioBackend:
    return SoundcardBackend()
