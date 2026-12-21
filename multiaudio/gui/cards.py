"""Cards shown in the main window: one card per device, and the empty state."""

from __future__ import annotations

from PySide6.QtCore import Qt, Signal
from PySide6.QtWidgets import QFrame, QGridLayout, QHBoxLayout, QPushButton, QVBoxLayout, QWidget

from ..backend import VolumeControl
from ..devices import DeviceInfo, pretty_name
from ..engine import MAX_DELAY_MS, MAX_VOLUME, OutputSettings
from . import platform
from .widgets import (
    ElidedLabel,
    KindTile,
    LevelBar,
    StatusLabel,
    ToggleSwitch,
    ValueSlider,
    label,
    set_prop,
)


def _card(role: str = "card") -> QFrame:
    f = QFrame()
    f.setProperty("role", role)
    return f


def _subtitle_row(device: DeviceInfo, extra: str = "") -> tuple[QHBoxLayout, QWidget]:
    """Chip with the device kind + muted detail text."""
    row = QHBoxLayout()
    row.setSpacing(8)
    chip = label(device.kind.label, "chip")
    row.addWidget(chip)
    _, endpoint = pretty_name(device.name)
    detail = " · ".join(x for x in (endpoint, extra) if x)
    detail_lbl = ElidedLabel(detail, "muted")
    row.addWidget(detail_lbl, 1)
    return row, detail_lbl


class DeviceCard(QFrame):
    """One output device. Every device, including the system default, gets this card.

    * Mirrored device: switch = mirror on/off, volume = its OS volume (or digital gain
      where the OS has no volume API), delay = alignment delay.
    * Source (system default): the OS plays it directly, so switch = OS mute and
      volume = OS volume (measured: neither changes what we capture for the others).
      It cannot be delayed: it plays first and the others are delayed to match.
    """

    enabledChanged = Signal(str, bool)
    settingsChanged = Signal(str)
    testRequested = Signal(str)

    def __init__(
        self,
        device: DeviceInfo,
        settings: OutputSettings,
        enabled: bool,
        volume_control: VolumeControl | None = None,
        is_source: bool = False,
    ) -> None:
        super().__init__()
        self.setProperty("role", "card")
        self.device = device
        self.settings = settings
        self.vol_ctl = volume_control
        self.is_source = is_source
        self.muted_by_app = False  # so we can unmute on exit
        if volume_control is not None:
            settings.volume = 1.0  # loudness comes from the OS volume, not digital gain
        root = QVBoxLayout(self)
        root.setContentsMargins(18, 16, 18, 16)
        root.setSpacing(12)

        # header: tile | title + chips | test | switch
        top = QHBoxLayout()
        top.setSpacing(14)
        self.tile = KindTile(device.kind, 40)
        top.addWidget(self.tile, 0, Qt.AlignmentFlag.AlignTop)
        text = QVBoxLayout()
        text.setSpacing(4)
        product, endpoint = pretty_name(device.name)
        self.title = ElidedLabel(product, "cardTitle")
        text.addWidget(self.title)
        sub = QHBoxLayout()
        sub.setSpacing(6)
        sub.addWidget(label(device.kind.label, "chip"))
        if is_source:
            default_chip = label("System default", "chipAccent")
            default_chip.setToolTip(
                "Your OS plays this device directly; the other devices get a copy of it.\n"
                f"Change it in {platform.default_device_tip()}."
            )
            sub.addWidget(default_chip)
        sub.addSpacing(2)
        sub.addWidget(ElidedLabel(endpoint, "muted"), 1)
        text.addLayout(sub)
        top.addLayout(text, 1)
        self.test_btn = QPushButton("Test")
        self.test_btn.setProperty("variant", "ghost")
        self.test_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        self.test_btn.setToolTip("Play a short chime on this device")
        self.test_btn.clicked.connect(lambda: self.testRequested.emit(self.device.id))
        top.addWidget(self.test_btn, 0, Qt.AlignmentFlag.AlignTop)
        self.switch = ToggleSwitch()
        if is_source:
            self.switch.setToolTip("Mute / unmute this device")
            if volume_control is None:
                self.switch.setEnabled(False)  # can't mute without an OS volume API
                enabled = True
            else:
                enabled = not volume_control.muted()
        else:
            self.switch.setToolTip("Play audio on this device")
        self.switch.setChecked(enabled)
        self.switch.toggled.connect(self._on_toggled)
        top.addWidget(self.switch, 0, Qt.AlignmentFlag.AlignTop)
        root.addLayout(top)

        # status + meter
        status_row = QHBoxLayout()
        status_row.setSpacing(12)
        self.status = StatusLabel()
        status_row.addWidget(self.status)
        self.meter = LevelBar(channels=1)
        status_row.addWidget(self.meter, 1)
        root.addLayout(status_row)

        # controls
        self.controls = QWidget()
        grid = QGridLayout(self.controls)
        grid.setContentsMargins(0, 0, 0, 0)
        grid.setHorizontalSpacing(12)
        grid.setVerticalSpacing(6)
        if volume_control is not None:
            self.volume = ValueSlider(0, 100, round(volume_control.volume() * 100), " %", 1)
            self.volume.setToolTip("This device's system volume (same as the OS volume mixer)")
        else:
            self.volume = ValueSlider(
                0, int(MAX_VOLUME * 100), round(settings.volume * 100), " %", 1
            )
            self.volume.setToolTip("Volume for this device only")
        grid.addWidget(label("Volume", "field"), 0, 0)
        grid.addWidget(self.volume, 0, 1)
        grid.addWidget(label("Delay", "field"), 1, 0)
        if is_source:
            note = label("Plays first, so delay the other devices to match it", "hint")
            note.setMinimumHeight(28)
            grid.addWidget(note, 1, 1)
            self.delay = None
        else:
            self.delay = ValueSlider(0, MAX_DELAY_MS, settings.delay_ms, " ms", 5)
            self.delay.setToolTip(
                "Delay this device to line it up with the others.\n"
                "Bluetooth is usually 100–200 ms behind wired audio."
            )
            self.delay.valueChanged.connect(self._on_delay)
            grid.addWidget(self.delay, 1, 1)
        grid.setColumnStretch(1, 1)
        root.addWidget(self.controls)

        self.volume.valueChanged.connect(self._on_volume)
        self._apply_enabled_look(enabled)

    # -------------------------------------------------------------- state
    def is_enabled(self) -> bool:
        return self.switch.isChecked()

    def set_status(self, text: str, tone: str, tooltip: str = "") -> None:
        self.status.set_status(text, tone, tooltip)
        set_prop(self, "error", tone == "error")

    def set_level(self, level: float) -> None:
        self.meter.set_levels(level)

    def update_device(self, device: DeviceInfo) -> None:
        self.device = device
        self.tile.set_kind(device.kind)

    def sync_from_system(self) -> None:
        """Pick up volume / mute changed elsewhere (volume keys, OS mixer, earbud buttons)."""
        ctl = self.vol_ctl
        if ctl is None:
            return
        try:
            vol, muted = round(ctl.volume() * 100), ctl.muted()
        except Exception:  # device just went away; the watcher will remove the card
            return
        user_dragging = self.volume.slider.isSliderDown() or self.volume.spin.hasFocus()
        if not user_dragging and self.volume.value() != vol:
            self.volume.set_value(vol)
        if self.is_source and self.switch.isChecked() == muted:
            self.muted_by_app = False  # changed outside the app: leave it as the user set it
            self.switch.blockSignals(True)
            self.switch.setChecked(not muted)
            self.switch.blockSignals(False)
            self._apply_enabled_look(not muted)
            self.enabledChanged.emit(self.device.id, not muted)

    # -------------------------------------------------------------- handlers
    def _on_toggled(self, checked: bool) -> None:
        if self.is_source and self.vol_ctl is not None:
            self.vol_ctl.set_muted(not checked)
            self.muted_by_app = not checked
        self._apply_enabled_look(checked)
        self.enabledChanged.emit(self.device.id, checked)

    def _apply_enabled_look(self, enabled: bool) -> None:
        set_prop(self, "active", enabled)
        self.controls.setVisible(enabled)  # off cards fold to a compact header

    def _on_volume(self, v: int) -> None:
        if self.vol_ctl is not None:
            self.vol_ctl.set_volume(v / 100.0)
        else:
            self.settings.volume = v / 100.0
        self.settingsChanged.emit(self.device.id)

    def _on_delay(self, v: int) -> None:
        self.settings.delay_ms = int(v)
        self.settingsChanged.emit(self.device.id)


class EmptyCard(QFrame):
    """Shown when there is nothing to mirror to yet."""

    def __init__(self) -> None:
        super().__init__()
        self.setProperty("role", "emptyCard")
        lay = QVBoxLayout(self)
        lay.setContentsMargins(24, 28, 24, 28)
        lay.setSpacing(6)
        lay.setAlignment(Qt.AlignmentFlag.AlignCenter)
        t = label("Connect another output", "emptyTitle")
        t.setAlignment(Qt.AlignmentFlag.AlignCenter)
        d = label(
            "Plug in wired earphones, pair Bluetooth earbuds or attach a speaker.\n"
            "It shows up here automatically.",
            "muted",
        )
        d.setAlignment(Qt.AlignmentFlag.AlignCenter)
        lay.addWidget(t)
        lay.addWidget(d)
