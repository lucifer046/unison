"""Background device polling so newly plugged / paired devices appear by themselves."""

from __future__ import annotations

import logging
import threading

from PySide6.QtCore import QObject, Signal

from ..backend import AudioBackend
from ..devices import DeviceInfo

log = logging.getLogger(__name__)


class DeviceWatcher(QObject):
    """Polls ``backend.list_outputs()`` on a worker thread and emits only on change.

    Signals are emitted from the worker thread; Qt queues them onto the GUI thread.
    """

    devicesChanged = Signal(list)  # list[DeviceInfo]
    failed = Signal(str)

    def __init__(self, backend: AudioBackend, interval_s: float = 2.0) -> None:
        super().__init__()
        self.backend = backend
        self.interval_s = interval_s
        self._wake = threading.Event()
        self._stop = threading.Event()
        self._last: tuple | None = None
        self._thread = threading.Thread(target=self._run, name="device-watcher", daemon=True)

    def start(self) -> None:
        self._thread.start()

    def refresh_now(self, force: bool = False) -> None:
        if force:
            self._last = None
        self._wake.set()

    def stop(self) -> None:
        self._stop.set()
        self._wake.set()
        self._thread.join(2.0)

    def _run(self) -> None:
        self.backend.thread_init()
        while not self._stop.is_set():
            try:
                devices: list[DeviceInfo] = self.backend.list_outputs()
                key = tuple(devices)
                if key != self._last:
                    self._last = key
                    self.devicesChanged.emit(devices)
            except Exception as exc:  # keep polling; surface the problem
                log.warning("Device scan failed: %s", exc)
                self.failed.emit(str(exc))
            self._wake.wait(self.interval_s)
            self._wake.clear()
