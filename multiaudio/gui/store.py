"""Remembers per-device choices (on/off, volume, delay), theme and window size between runs."""

from __future__ import annotations

import json

from PySide6.QtCore import QByteArray, QSettings

from ..engine import OutputSettings


class SettingsStore:
    def __init__(self, settings: QSettings | None = None) -> None:
        self.q = settings or QSettings("MultiAudio", "MultiAudio")

    # outputs: {device_id: {"enabled": bool, "volume": float, "delay_ms": int}}
    def load_outputs(self) -> dict[str, tuple[bool, OutputSettings]]:
        try:
            raw = json.loads(str(self.q.value("outputs", "{}")))
        except (TypeError, ValueError):
            return {}
        out = {}
        for dev_id, v in raw.items():
            if not isinstance(v, dict):
                continue
            s = OutputSettings(volume=v.get("volume", 1.0), delay_ms=v.get("delay_ms", 0)).clamp()
            out[dev_id] = (bool(v.get("enabled", False)), s)
        return out

    def save_outputs(self, outputs: dict[str, tuple[bool, OutputSettings]]) -> None:
        data = {
            dev_id: {"enabled": en, "volume": round(s.volume, 3), "delay_ms": s.delay_ms}
            for dev_id, (en, s) in outputs.items()
        }
        self.q.setValue("outputs", json.dumps(data))

    def theme(self) -> str | None:
        v = self.q.value("theme")
        return str(v) if v else None

    def set_theme(self, name: str) -> None:
        self.q.setValue("theme", name)

    def geometry(self) -> QByteArray | None:
        v = self.q.value("geometry")
        return v if isinstance(v, QByteArray) else None

    def set_geometry(self, data: QByteArray) -> None:
        self.q.setValue("geometry", data)
