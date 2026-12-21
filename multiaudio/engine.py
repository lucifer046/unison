"""Multi-output mirroring engine.

Audio flow::

    system default output ──(OS plays it natively)──► you hear it there
            │
            └─ loopback capture thread ──fan-out──► OutputSink A ─► device A
                                               ├─► OutputSink B ─► device B
                                               └─► ...

* One capture thread records what the *source* (Windows default output) plays.
* Each ticked output gets an ``OutputSink``: its own small queue, delay line,
  gain ramp, level meter and playback thread. Sinks can be added / removed /
  re-tuned while running.
* Queues are tiny (``max_latency_ms``) and drop the oldest block when full, so
  latency can never creep up.
* The source device itself is never a sink (it would play twice).
"""

from __future__ import annotations

import enum
import logging
import math
import queue
import threading
from dataclasses import dataclass

import numpy as np

from .backend import AudioBackend
from .devices import DeviceInfo
from .dsp import DelayLine, GainRamp, LevelMeter, ensure_channels, make_test_tone, ms_to_frames

log = logging.getLogger(__name__)

MAX_VOLUME = 1.5
MAX_DELAY_MS = 500
RETRY_SECONDS = 1.5


class SinkState(str, enum.Enum):
    IDLE = "idle"
    STARTING = "starting"
    PLAYING = "playing"
    ERROR = "error"


@dataclass
class OutputSettings:
    """Per-output user settings. Mutated by the UI, read by the audio thread each block."""

    volume: float = 1.0  # 0.0 .. MAX_VOLUME
    delay_ms: int = 0  # 0 .. MAX_DELAY_MS
    muted: bool = False

    def clamp(self) -> OutputSettings:
        self.volume = min(MAX_VOLUME, max(0.0, float(self.volume)))
        self.delay_ms = min(MAX_DELAY_MS, max(0, int(self.delay_ms)))
        return self


class OutputSink:
    """One mirrored output device with its own playback thread."""

    def __init__(
        self,
        backend: AudioBackend,
        device: DeviceInfo,
        settings: OutputSettings,
        samplerate: int,
        blocksize: int,
        max_queue_blocks: int,
    ) -> None:
        self.backend = backend
        self.device = device
        self.settings = settings
        self.samplerate = samplerate
        self.blocksize = blocksize
        self.channels = min(2, device.channels)
        self.state = SinkState.IDLE
        self.error: str | None = None
        self._queue: queue.Queue[np.ndarray] = queue.Queue(maxsize=max_queue_blocks * 2)
        self._stop = threading.Event()
        self._thread: threading.Thread | None = None
        self._meter = LevelMeter(channels=2)
        self._meter_lock = threading.Lock()
        self.max_pending_frames = max_queue_blocks * blocksize
        # Health counters (read by diagnostics and hardware tests).
        self.frames_played = 0
        self.frames_dropped = 0
        self.underruns = 0

    # -------------------------------------------------------------- control
    def start(self) -> None:
        if self._thread and self._thread.is_alive():
            return
        self._stop.clear()
        self.state = SinkState.STARTING
        self._thread = threading.Thread(
            target=self._run, name=f"sink:{self.device.name}", daemon=True
        )
        self._thread.start()

    def stop(self, timeout: float = 1.0) -> None:
        self._stop.set()
        if self._thread and self._thread is not threading.current_thread():
            self._thread.join(timeout)
        self._thread = None
        self.state = SinkState.IDLE
        with self._meter_lock:
            self._meter.reset()

    def push(self, block: np.ndarray) -> None:
        """Called from the capture thread. Never blocks; drops the oldest block when full."""
        try:
            self._queue.put_nowait(block)
        except queue.Full:
            try:
                self._queue.get_nowait()
            except queue.Empty:
                pass
            try:
                self._queue.put_nowait(block)
            except queue.Full:
                pass

    def levels(self) -> tuple[float, float]:
        with self._meter_lock:
            left, right = self._meter.levels
        return float(left), float(right)

    # -------------------------------------------------------------- thread
    def _run(self) -> None:
        self.backend.thread_init()
        delay = DelayLine(channels=self.channels)
        gain = GainRamp(self.settings.volume)
        while not self._stop.is_set():
            try:
                with self.backend.open_player(
                    self.device.id, self.samplerate, self.channels, self.blocksize
                ) as player:
                    self.state, self.error = SinkState.PLAYING, None
                    self._drain()  # start fresh: no stale audio
                    self._play_loop(player, delay, gain)
            except Exception as exc:  # device unplugged, format refused, ...
                if self._stop.is_set():
                    break
                self.state, self.error = SinkState.ERROR, _short_error(exc)
                log.warning("Output %s failed: %s", self.device.name, exc)
                self._stop.wait(RETRY_SECONDS)

    def _play_loop(self, player, delay: DelayLine, gain: GainRamp) -> None:  # noqa: ANN001
        """Feed the device without ever blocking inside ``player.play``.

        soundcard's ``play()`` waits for buffer space with ``time.sleep(0.001)``,
        which stretches to ~20 ms while other audio threads run. Writing 512-frame
        blocks that way only reached ~25k of 48k frames/s and the mirror sounded
        like a harsh buzz. So: process everything queued into ``pending``, then
        write only what the device buffer can take right now.
        """
        pending = np.zeros((0, self.channels), dtype=np.float32)
        max_pending = self.max_pending_frames
        while not self._stop.is_set():
            try:
                blocks = [self._queue.get(timeout=0.05)]
            except queue.Empty:
                blocks = []
            while True:
                try:
                    blocks.append(self._queue.get_nowait())
                except queue.Empty:
                    break
            if blocks:
                pending = np.concatenate(
                    [pending, *(self._process(b, delay, gain) for b in blocks)]
                )
            if len(pending) > max_pending:  # device clock slower than the source: stay low-latency
                excess = len(pending) - max_pending
                self.frames_dropped += excess
                pending = pending[excess:]
            if not len(pending):
                continue
            free = player.writable_frames()
            if free is None:  # backend can't tell: fall back to a blocking write
                player.play(pending)
                self.frames_played += len(pending)
                pending = pending[:0]
                continue
            if free >= player.buffer_frames:
                self.underruns += 1
            n = min(free, len(pending))
            if n:
                player.play(pending[:n])
                self.frames_played += n
                pending = pending[n:]

    def _process(self, block: np.ndarray, delay: DelayLine, gain: GainRamp) -> np.ndarray:
        s = self.settings
        block = ensure_channels(block, self.channels)
        delay.set_delay_frames(ms_to_frames(s.delay_ms, self.samplerate))
        block = delay.process(block)
        block = gain.process(block, 0.0 if s.muted else s.volume)
        block = np.clip(block, -1.0, 1.0)
        with self._meter_lock:
            self._meter.update(block)
        return block

    def _drain(self) -> None:
        while True:
            try:
                self._queue.get_nowait()
            except queue.Empty:
                return


class MultiOutputEngine:
    """Captures the source device and mirrors it to any number of outputs."""

    def __init__(
        self,
        backend: AudioBackend,
        samplerate: int = 48000,
        blocksize: int = 512,
        max_latency_ms: int = 80,
    ) -> None:
        self.backend = backend
        self.samplerate = samplerate
        self.blocksize = blocksize
        block_ms = 1000.0 * blocksize / samplerate
        self.max_queue_blocks = max(2, math.ceil(max_latency_ms / block_ms))

        self._source_id: str | None = None
        self._sinks: dict[str, OutputSink] = {}
        self._lock = threading.RLock()
        self._stop = threading.Event()
        self._capture_thread: threading.Thread | None = None
        self._meter = LevelMeter(channels=2)
        self._meter_lock = threading.Lock()
        self.capture_error: str | None = None
        self.running = False

    # -------------------------------------------------------------- lifecycle
    def start(self, source_id: str) -> None:
        with self._lock:
            if self.running:
                self.set_source(source_id)
                return
            self.set_source(source_id)
            self.running = True
            self._stop.clear()
            self.capture_error = None
            for sink in self._sinks.values():
                sink.start()
            self._capture_thread = threading.Thread(
                target=self._capture_run, name="capture", daemon=True
            )
            self._capture_thread.start()

    def stop(self) -> None:
        with self._lock:
            if not self.running:
                return
            self.running = False
            self._stop.set()
            thread, self._capture_thread = self._capture_thread, None
            sinks = list(self._sinks.values())
        if thread:
            thread.join(1.5)
        for sink in sinks:
            sink.stop()
        with self._meter_lock:
            self._meter.reset()

    @property
    def source_id(self) -> str | None:
        return self._source_id

    def set_source(self, source_id: str) -> None:
        """Switch which device is captured (e.g. the Windows default changed)."""
        with self._lock:
            self._source_id = source_id
            if source_id in self._sinks:  # never mirror the source to itself
                self._sinks.pop(source_id).stop()

    # -------------------------------------------------------------- outputs
    def add_output(self, device: DeviceInfo, settings: OutputSettings | None = None) -> None:
        with self._lock:
            if device.id in self._sinks or device.id == self._source_id:
                return
            sink = OutputSink(
                self.backend,
                device,
                (settings or OutputSettings()).clamp(),
                self.samplerate,
                self.blocksize,
                self.max_queue_blocks,
            )
            self._sinks[device.id] = sink
            if self.running:
                sink.start()

    def remove_output(self, device_id: str) -> None:
        with self._lock:
            sink = self._sinks.pop(device_id, None)
        if sink:
            sink.stop()

    def sync_outputs(self, wanted: dict[str, tuple[DeviceInfo, OutputSettings]]) -> None:
        """Make the set of sinks equal ``wanted`` (minus the source device)."""
        with self._lock:
            for dev_id in list(self._sinks):
                if dev_id not in wanted or dev_id == self._source_id:
                    self.remove_output(dev_id)
            for dev_id, (device, settings) in wanted.items():
                if dev_id != self._source_id and dev_id not in self._sinks:
                    self.add_output(device, settings)

    def outputs(self) -> dict[str, OutputSink]:
        with self._lock:
            return dict(self._sinks)

    def source_levels(self) -> tuple[float, float]:
        with self._meter_lock:
            left, right = self._meter.levels
        return float(left), float(right)

    # -------------------------------------------------------------- capture thread
    def _capture_run(self) -> None:
        self.backend.thread_init()
        while not self._stop.is_set():
            source = self._source_id
            if source is None:
                self._stop.wait(0.2)
                continue
            try:
                with self.backend.open_loopback(source, self.samplerate, 2, self.blocksize) as rec:
                    self.capture_error = None
                    while not self._stop.is_set() and source == self._source_id:
                        block = ensure_channels(
                            np.asarray(rec.record(numframes=self.blocksize), dtype=np.float32), 2
                        )
                        with self._meter_lock:
                            self._meter.update(block)
                        with self._lock:
                            sinks = list(self._sinks.values())
                        for sink in sinks:
                            sink.push(block.copy())
            except Exception as exc:
                if self._stop.is_set():
                    break
                self.capture_error = _short_error(exc)
                log.warning("Capture from %s failed: %s", source, exc)
                self._stop.wait(RETRY_SECONDS)


def play_test_tone(
    backend: AudioBackend, devices: list[DeviceInfo], samplerate: int = 48000
) -> dict[str, str | None]:
    """Play a short chime on every device at once. Returns {device_id: error or None}."""
    tone = make_test_tone(samplerate)
    # play() returns once the data is queued and closing the stream cuts it, so pad with silence.
    tone = np.concatenate([tone, np.zeros((samplerate // 5, tone.shape[1]), np.float32)])
    results: dict[str, str | None] = {}

    def worker(dev: DeviceInfo) -> None:
        backend.thread_init()
        channels = min(2, dev.channels)
        try:
            with backend.open_player(dev.id, samplerate, channels, 1024) as player:
                player.play(ensure_channels(tone, channels))
            results[dev.id] = None
        except Exception as exc:
            results[dev.id] = _short_error(exc)

    threads = [threading.Thread(target=worker, args=(d,), daemon=True) for d in devices]
    for t in threads:
        t.start()
    for t in threads:
        t.join(3.0)
    return results


def _short_error(exc: BaseException) -> str:
    text = str(exc).strip().splitlines()[0] if str(exc).strip() else type(exc).__name__
    return text[:160]
