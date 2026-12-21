"""Demo AudioBackend with made-up devices, used only by tools/screenshot.py --fake
so the UI can be shown with Bluetooth / HDMI / error states that are not plugged in.
Tests run against real hardware (tests/test_hardware.py), not this."""

from __future__ import annotations

import threading
import time
from contextlib import contextmanager

import numpy as np

from multiaudio.devices import DeviceInfo, DeviceKind


class FakeRecorder:
    def __init__(self, samplerate: int, channels: int, value: float) -> None:
        self.samplerate = samplerate
        self.channels = channels
        self.value = value

    def record(self, numframes: int) -> np.ndarray:
        time.sleep(numframes / self.samplerate)  # behave like a real-time stream
        return np.full((numframes, self.channels), self.value, dtype=np.float32)


class FakePlayer:
    buffer_frames = 0

    def __init__(self) -> None:
        self.blocks: list[np.ndarray] = []

    def writable_frames(self) -> None:
        return None

    def play(self, data: np.ndarray) -> None:
        self.blocks.append(np.array(data, copy=True))

    @property
    def frames(self) -> np.ndarray:
        return np.concatenate(self.blocks) if self.blocks else np.zeros((0, 2), np.float32)


class FakeBackend:
    name = "fake"
    supports_loopback = True

    def __init__(self, devices: list[DeviceInfo] | None = None, value: float = 0.5) -> None:
        self.devices = devices or [
            DeviceInfo("wired", "Headphones (Wired)", DeviceKind.WIRED, is_default=True),
            DeviceInfo("bt", "Headphones (Buds)", DeviceKind.BLUETOOTH),
            DeviceInfo("spk", "Speakers", DeviceKind.SPEAKERS),
        ]
        self.value = value
        self.players: dict[str, FakePlayer] = {}
        self.failing: set[str] = set()
        self.volumes: dict[str, FakeVolume] = {}
        self.lock = threading.Lock()

    def list_outputs(self) -> list[DeviceInfo]:
        return list(self.devices)

    @contextmanager
    def open_loopback(self, device_id, samplerate, channels, blocksize):  # noqa: ANN001
        yield FakeRecorder(samplerate, channels, self.value)

    @contextmanager
    def open_player(self, device_id, samplerate, channels, blocksize):  # noqa: ANN001
        if device_id in self.failing:
            raise RuntimeError(f"device {device_id} unplugged")
        player = FakePlayer()
        with self.lock:
            self.players[device_id] = player
        yield player

    def thread_init(self) -> None:
        pass

    def volume_control(self, device_id):  # noqa: ANN001, ANN201
        return self.volumes.setdefault(device_id, FakeVolume())


class FakeVolume:
    def __init__(self, volume: float = 0.6) -> None:
        self._v, self._m = volume, False

    def volume(self) -> float:
        return self._v

    def set_volume(self, value: float) -> None:
        self._v = value

    def muted(self) -> bool:
        return self._m

    def set_muted(self, muted: bool) -> None:
        self._m = muted
