"""Main window: wires device discovery, the engine and the cards together.

Data flow:
    DeviceWatcher.devicesChanged ─► _on_devices ─► cards added/removed, engine.set_source
    card toggles / sliders        ─► OutputSettings mutated in place ─► engine.sync_outputs
    30 fps QTimer                 ─► _tick reads engine levels/states ─► meters + status text
"""

from __future__ import annotations

import threading

from PySide6.QtCore import QSize, Qt, QTimer, Signal
from PySide6.QtGui import QCloseEvent, QKeySequence, QShortcut
from PySide6.QtWidgets import (
    QFrame,
    QGridLayout,
    QHBoxLayout,
    QLabel,
    QPushButton,
    QScrollArea,
    QSizePolicy,
    QVBoxLayout,
    QWidget,
)

from .. import APP_NAME
from ..backend import AudioBackend
from ..devices import DeviceInfo, DeviceKind, pretty_name
from ..engine import MultiOutputEngine, OutputSettings, SinkState, play_test_tone
from . import platform, theme
from .cards import DeviceCard, EmptyCard
from .icons import app_icon, make_icon
from .store import SettingsStore
from .watcher import DeviceWatcher
from .widgets import IconButton, StatusLabel, label, set_prop

KIND_ORDER = [
    DeviceKind.BLUETOOTH,
    DeviceKind.WIRED,
    DeviceKind.USB,
    DeviceKind.SPEAKERS,
    DeviceKind.HDMI,
    DeviceKind.OTHER,
    DeviceKind.VIRTUAL,
]
TWO_COLUMN_MIN_WIDTH = 860


class MainWindow(QWidget):
    _testDone = Signal(dict, list)

    def __init__(self, backend: AudioBackend, themes: theme.ThemeManager, store: SettingsStore):
        super().__init__()
        self.backend = backend
        self.themes = themes
        self.store = store
        self.engine = MultiOutputEngine(backend)
        self.watcher = DeviceWatcher(backend)

        self.devices: dict[str, DeviceInfo] = {}
        self.source: DeviceInfo | None = None
        self.cards: dict[str, DeviceCard] = {}
        self.saved = store.load_outputs()  # id -> (enabled, settings); survives unplugging
        self._banner_dismissed = False
        self._columns = 0
        self._flash: tuple[str, str] | None = None  # temporary footer message (text, tone)
        self._ticks = 0

        self.setObjectName("root")
        self.setWindowTitle(APP_NAME)
        self.setWindowIcon(app_icon())
        self.setMinimumSize(600, 560)
        self.resize(980, 720)
        if geo := store.geometry():
            self.restoreGeometry(geo)

        self._build()
        self._save_timer = QTimer(self, singleShot=True, interval=400, timeout=self._save)
        self._tick_timer = QTimer(self, interval=33, timeout=self._tick)
        self._tick_timer.start()

        self.watcher.devicesChanged.connect(self._on_devices)
        self.watcher.failed.connect(
            lambda msg: self._flash_status(f"Device scan failed: {msg}", "error")
        )
        self._testDone.connect(self._on_test_done)
        themes.changed.connect(self._on_theme)
        QShortcut(QKeySequence("Ctrl+Return"), self, activated=self._toggle_run)
        QShortcut(QKeySequence("F5"), self, activated=lambda: self.watcher.refresh_now(True))
        self.watcher.start()
        self._on_theme(theme.current())

    # ================================================================== layout
    def _build(self) -> None:
        root = QVBoxLayout(self)
        root.setContentsMargins(0, 0, 0, 0)
        root.setSpacing(0)
        root.addWidget(self._build_header())

        scroll = QScrollArea()
        scroll.setWidgetResizable(True)
        scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
        body = QWidget()
        body.setObjectName("scrollBody")
        col = QVBoxLayout(body)
        col.setContentsMargins(28, 4, 28, 28)
        col.setSpacing(10)

        out_hdr = QHBoxLayout()
        out_hdr.setSpacing(8)
        out_hdr.addWidget(label("DEVICES", "section"))
        self.count_lbl = label("", "count")
        out_hdr.addWidget(self.count_lbl)
        out_hdr.addStretch(1)
        self.test_all_btn = QPushButton("Test all")
        self.test_all_btn.setProperty("variant", "ghost")
        self.test_all_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        self.test_all_btn.setToolTip("Chime on every switched-on device at once")
        self.test_all_btn.clicked.connect(self._test_all)
        out_hdr.addWidget(self.test_all_btn)
        col.addLayout(out_hdr)

        self.grid_host = QWidget()
        self.grid = QGridLayout(self.grid_host)
        self.grid.setContentsMargins(0, 0, 0, 0)
        self.grid.setHorizontalSpacing(14)
        self.grid.setVerticalSpacing(14)
        col.addWidget(self.grid_host)
        self.empty_card = EmptyCard()

        self.banner = self._build_banner()
        col.addSpacing(4)
        col.addWidget(self.banner)
        col.addStretch(1)
        scroll.setWidget(body)
        root.addWidget(scroll, 1)
        root.addWidget(self._build_footer())
        self._fixup_section_fonts(body)

    def _build_header(self) -> QFrame:
        header = QFrame()
        header.setObjectName("header")
        lay = QHBoxLayout(header)
        lay.setContentsMargins(28, 22, 22, 16)
        lay.setSpacing(14)
        self.logo = QLabel()
        self.logo.setFixedSize(40, 40)
        lay.addWidget(self.logo)
        titles = QVBoxLayout()
        titles.setSpacing(2)
        titles.addWidget(label(APP_NAME, "title"))
        titles.addWidget(label("Play your computer's sound on several outputs at once", "subtitle"))
        lay.addLayout(titles, 1)

        pill = QFrame()
        pill.setProperty("role", "pill")
        pl = QHBoxLayout(pill)
        pl.setContentsMargins(12, 6, 14, 6)
        self.live_status = StatusLabel()
        pl.addWidget(self.live_status)
        lay.addWidget(pill, 0, Qt.AlignmentFlag.AlignVCenter)
        lay.addSpacing(6)

        self.refresh_btn = IconButton("refresh", "Rescan devices (F5)")
        self.refresh_btn.clicked.connect(lambda: self.watcher.refresh_now(True))
        self.settings_btn = IconButton("sliders", "Open system sound settings")
        self.settings_btn.clicked.connect(self._open_sound_settings)
        self.theme_btn = IconButton("sun", "Switch light / dark")
        self.theme_btn.clicked.connect(self._toggle_theme)
        for b in (self.refresh_btn, self.settings_btn, self.theme_btn):
            lay.addWidget(b, 0, Qt.AlignmentFlag.AlignVCenter)
        self._paint_logo()
        return header

    def _build_banner(self) -> QFrame:
        banner = QFrame()
        banner.setProperty("role", "banner")
        lay = QHBoxLayout(banner)
        lay.setContentsMargins(16, 12, 10, 12)
        lay.setSpacing(12)
        self.banner_icon = QLabel()
        self.banner_icon.setFixedSize(20, 20)
        lay.addWidget(self.banner_icon, 0, Qt.AlignmentFlag.AlignTop)
        self.banner_text = QLabel()
        self.banner_text.setWordWrap(True)
        self.banner_text.setTextFormat(Qt.TextFormat.RichText)
        lay.addWidget(self.banner_text, 1)
        self.banner_action = QPushButton("Open sound settings")
        self.banner_action.setCursor(Qt.CursorShape.PointingHandCursor)
        self.banner_action.clicked.connect(self._open_sound_settings)
        lay.addWidget(self.banner_action, 0, Qt.AlignmentFlag.AlignVCenter)
        self.banner_close = IconButton("close", "Dismiss", 14)
        self.banner_close.clicked.connect(self._dismiss_banner)
        lay.addWidget(self.banner_close, 0, Qt.AlignmentFlag.AlignTop)
        banner.hide()
        return banner

    def _build_footer(self) -> QFrame:
        footer = QFrame()
        footer.setObjectName("footer")
        lay = QHBoxLayout(footer)
        lay.setContentsMargins(28, 14, 22, 14)
        lay.setSpacing(16)
        self.footer_status = StatusLabel()
        self.footer_status.setSizePolicy(QSizePolicy.Policy.Ignored, QSizePolicy.Policy.Preferred)
        lay.addWidget(self.footer_status, 1)
        self.run_btn = QPushButton()
        self.run_btn.setCursor(Qt.CursorShape.PointingHandCursor)
        self.run_btn.setIconSize(QSize(16, 16))
        self.run_btn.setMinimumWidth(190)
        self.run_btn.setToolTip("Start / stop (Ctrl+Enter)")
        self.run_btn.clicked.connect(self._toggle_run)
        lay.addWidget(self.run_btn)
        return footer

    def _fixup_section_fonts(self, root: QWidget) -> None:
        """Letter-spacing is not supported by Qt stylesheets, so set it on the font."""
        for lbl in root.findChildren(QLabel):
            if lbl.property("role") == "section":
                f = lbl.font()
                f.setLetterSpacing(f.SpacingType.AbsoluteSpacing, 1.2)
                lbl.setFont(f)

    def _paint_logo(self) -> None:
        p = theme.current()
        self.logo.setPixmap(app_icon(p.accent, p.surface2).pixmap(40, 40))

    # ================================================================== devices
    def _on_devices(self, devices: list[DeviceInfo]) -> None:
        self.devices = {d.id: d for d in devices}
        new_source = next((d for d in devices if d.is_default), None)
        source_changed = (new_source.id if new_source else None) != (
            self.source.id if self.source else None
        )
        if source_changed and self.engine.running:
            if new_source:
                self.engine.set_source(new_source.id)
                self._flash_status(f"System default changed to {self._short(new_source)}", "busy")
            else:
                self._stop()
        self.source = new_source

        ordered = sorted(
            devices, key=lambda d: (not d.is_default, KIND_ORDER.index(d.kind), d.name.lower())
        )
        for dev_id in list(self.cards):
            dev = self.devices.get(dev_id)
            card = self.cards[dev_id]
            # gone, or switched between "system default" and "mirrored": rebuild the card
            if dev is None or card.is_source != dev.is_default:
                self._drop_card(dev_id)
        for dev in ordered:
            if dev.id in self.cards:
                self.cards[dev.id].update_device(dev)
            else:
                self.cards[dev.id] = self._make_card(dev)
        self._order = [d.id for d in ordered]
        self._columns = 0  # force relayout
        self._relayout()
        self._sync_engine()
        self._update_controls()

    def _make_card(self, dev: DeviceInfo) -> DeviceCard:
        enabled, settings = self.saved.get(dev.id, (False, OutputSettings()))
        card = DeviceCard(
            dev,
            settings,
            enabled,
            volume_control=self.backend.volume_control(dev.id),
            is_source=dev.is_default,
        )
        card.enabledChanged.connect(self._on_card_enabled)
        card.settingsChanged.connect(lambda _id: self._save_timer.start())
        card.testRequested.connect(lambda dev_id: self._test([self.devices[dev_id]]))
        return card

    def _drop_card(self, dev_id: str) -> None:
        card = self.cards.pop(dev_id)
        self._release_mute(card)
        if not card.is_source:
            self._remember(card)
        card.setParent(None)
        card.deleteLater()

    @staticmethod
    def _release_mute(card: DeviceCard) -> None:
        """Undo a mute this app applied to the system default device."""
        if card.is_source and card.muted_by_app and card.vol_ctl is not None:
            try:
                card.vol_ctl.set_muted(False)
            except Exception:
                pass

    def _relayout(self) -> None:
        cols = 2 if self.width() >= TWO_COLUMN_MIN_WIDTH else 1
        if cols == self._columns:
            return
        self._columns = cols
        while self.grid.count():
            item = self.grid.takeAt(0)
            if item.widget():
                item.widget().setParent(self.grid_host)
        order = getattr(self, "_order", [])
        for i, dev_id in enumerate(order):
            card = self.cards[dev_id]
            self.grid.addWidget(card, i // cols, i % cols, Qt.AlignmentFlag.AlignTop)
            card.show()
        if len(order) < 2:  # nothing to mirror to yet
            self.empty_card.show()
            row, col = divmod(len(order), cols)
            self.grid.addWidget(self.empty_card, row, col, Qt.AlignmentFlag.AlignTop)
        else:
            self.empty_card.hide()
        for c in range(2):
            self.grid.setColumnStretch(c, 1 if c < cols else 0)

    def resizeEvent(self, event) -> None:  # noqa: N802, ANN001
        super().resizeEvent(event)
        self._relayout()

    # ================================================================== engine
    def _wanted(self) -> dict[str, tuple[DeviceInfo, OutputSettings]]:
        return {
            dev_id: (card.device, card.settings)
            for dev_id, card in self.cards.items()
            if card.is_enabled() and not card.is_source
        }

    def _sync_engine(self) -> None:
        if self.engine.running:
            self.engine.sync_outputs(self._wanted())

    def _on_card_enabled(self, _dev_id: str, _enabled: bool) -> None:
        self._sync_engine()
        self._save_timer.start()
        self._update_controls()

    def _toggle_run(self) -> None:
        if self.engine.running:
            self._stop()
        else:
            self._start()

    def _start(self) -> None:
        if not self.source:
            self._flash_status("No system output device to capture.", "error")
            return
        if not self._wanted():
            self._flash_status("Switch on at least one output first.", "warn")
            return
        self.engine.sync_outputs(self._wanted())
        self.engine.start(self.source.id)
        self._update_controls()

    def _stop(self) -> None:
        self.engine.stop()
        self._update_controls()

    # ================================================================== periodic UI
    def _tick(self) -> None:
        running = self.engine.running
        self._ticks += 1
        if self._ticks % 15 == 0:  # ~2x per second: follow OS volume keys / mixer
            for card in self.cards.values():
                card.sync_from_system()
        sinks = self.engine.outputs() if running else {}
        playing = 0
        for dev_id, card in self.cards.items():
            sink = sinks.get(dev_id)
            if card.is_source:
                if not card.is_enabled():
                    card.set_status("Muted", "idle")
                    card.set_level(0.0)
                elif running:
                    playing += 1
                    card.set_status("Playing", "ok", "Your OS plays this device directly")
                    card.set_level(max(self.engine.source_levels()))
                else:
                    card.set_status("Ready", "idle")
                    card.set_level(0.0)
            elif not card.is_enabled():
                card.set_status("Off", "idle")
                card.set_level(0.0)
            elif not running:
                card.set_status("Ready", "idle")
                card.set_level(0.0)
            elif sink is None:
                card.set_status("Waiting", "busy")
            elif sink.state is SinkState.PLAYING:
                playing += 1
                card.set_status("Playing", "ok")
                card.set_level(max(sink.levels()))
            elif sink.state is SinkState.ERROR:
                card.set_status("Unavailable", "error", sink.error or "")
                card.set_level(0.0)
            else:
                card.set_status("Connecting…", "busy")
        self._update_status_texts(running, playing)

    def _update_status_texts(self, running: bool, playing: int) -> None:
        if running:
            n = playing
            self.live_status.set_status(f"Live · {n} device{'s' if n != 1 else ''}", "ok")
        else:
            self.live_status.set_status("Idle", "idle")

        if self.engine.capture_error and running:
            text = f"Can't capture the system output: {self.engine.capture_error}"
            self.footer_status.set_status(text, "error", text)
        elif self._flash:
            self.footer_status.set_status(*self._flash)
        elif running and self.source:
            self.footer_status.set_status(
                f"Playing on {playing} device{'s' if playing != 1 else ''}", "ok"
            )
        elif len(self.cards) < 2:
            self.footer_status.set_status("Waiting for a second output device…", "idle")
        elif not self._wanted():
            self.footer_status.set_status(
                "Switch on the devices you want, then press Start.", "idle"
            )
        else:
            self.footer_status.set_status("Ready. Press Start, then play anything.", "idle")

    def _update_controls(self) -> None:
        running = self.engine.running
        p = theme.current()
        if running:
            self.run_btn.setText("  Stop")
            set_prop(self.run_btn, "variant", "stop")
            self.run_btn.setIcon(make_icon("stop", p.danger, 16))
            self.run_btn.setEnabled(True)
        else:
            self.run_btn.setText("  Start mirroring")
            set_prop(self.run_btn, "variant", "primary")
            can_start = bool(self.source and self._wanted())
            self.run_btn.setEnabled(can_start)
            self.run_btn.setIcon(make_icon("play", p.on_accent if can_start else p.dim, 16))
        n = len(self.cards)
        on = sum(c.is_enabled() for c in self.cards.values())
        self.count_lbl.setText(f"{on} of {n} on" if n else "")
        self.test_all_btn.setEnabled(bool(self.source))
        self._update_banner()

    # ================================================================== banner
    def _update_banner(self) -> None:
        p = theme.current()
        if not self.backend.supports_loopback:
            set_prop(self.banner, "tone", "danger")
            self.banner_icon.setPixmap(make_icon("info", p.danger, 20).pixmap(20, 20))
            self.banner_text.setText(
                "<b>macOS can't share system audio on its own.</b> Install a free virtual "
                "device such as BlackHole, make it the default output, then come back."
            )
            self.banner_close.hide()
            self.banner.show()
            return
        bt_on = any(
            c.device.kind is DeviceKind.BLUETOOTH and c.is_enabled() and not c.is_source
            for c in self.cards.values()
        )
        source_is_bt = self.source is not None and self.source.kind is DeviceKind.BLUETOOTH
        if bt_on and not source_is_bt and not self._banner_dismissed:
            set_prop(self.banner, "tone", "warn")
            self.banner_icon.setPixmap(make_icon("info", p.warning, 20).pixmap(20, 20))
            self.banner_text.setText(
                "<b>Tip for perfect sync:</b> Bluetooth is usually 100–200 ms behind wired audio "
                "and only the mirrored devices can be delayed. Make your Bluetooth device the "
                f"system default in {platform.default_device_tip()}, then raise the "
                "<b>Delay</b> on the wired ones until voices line up."
            )
            self.banner_close.show()
            self.banner.show()
        else:
            self.banner.hide()

    def _dismiss_banner(self) -> None:
        self._banner_dismissed = True
        self.banner.hide()

    # ================================================================== actions
    def _test(self, devices: list[DeviceInfo]) -> None:
        devices = [d for d in devices if d]
        if not devices:
            return
        names = ", ".join(self._short(d) for d in devices)
        self._flash_status(f"Playing a chime on {names}…", "busy", ms=2500)

        def run() -> None:
            results = play_test_tone(self.backend, devices)
            self._testDone.emit(results, devices)

        threading.Thread(target=run, name="test-tone", daemon=True).start()

    def _test_all(self) -> None:
        self._test([c.device for c in self.cards.values() if c.is_enabled()])

    def _on_test_done(self, results: dict, devices: list) -> None:
        failed = [d for d in devices if results.get(d.id)]
        if failed:
            d = failed[0]
            self._flash_status(
                f"Chime failed on {self._short(d)}: {results[d.id]}", "error", ms=6000
            )

    def _open_sound_settings(self) -> None:
        if not platform.open_sound_settings():
            self._flash_status("Couldn't open sound settings on this system.", "warn")

    def _toggle_theme(self) -> None:
        self.themes.toggle()
        self.store.set_theme(theme.current().name)

    def _on_theme(self, palette: theme.Palette) -> None:
        self.theme_btn.set_icon_name("sun" if palette.is_dark else "moon")
        for b in (self.refresh_btn, self.settings_btn, self.theme_btn, self.banner_close):
            b.refresh_icon()
        self._paint_logo()
        self._update_controls()
        platform.style_title_bar(self, palette.is_dark, palette.bg, palette.border)
        for w in self.findChildren(QWidget):
            w.update()

    # ================================================================== helpers
    def _flash_status(self, text: str, tone: str, ms: int = 4000) -> None:
        self._flash = (text, tone)
        QTimer.singleShot(ms, self._clear_flash_if(text))

    def _clear_flash_if(self, text: str):  # noqa: ANN202
        def clear() -> None:
            if self._flash and self._flash[0] == text:
                self._flash = None

        return clear

    @staticmethod
    def _short(device: DeviceInfo) -> str:
        return pretty_name(device.name)[0]

    def _remember(self, card: DeviceCard) -> None:
        self.saved[card.device.id] = (card.is_enabled(), card.settings)

    def _save(self) -> None:
        for card in self.cards.values():
            if not card.is_source:
                self._remember(card)
        self.store.save_outputs(self.saved)

    def showEvent(self, event) -> None:  # noqa: N802, ANN001
        super().showEvent(event)
        p = theme.current()
        platform.style_title_bar(self, p.is_dark, p.bg, p.border)

    def closeEvent(self, event: QCloseEvent) -> None:  # noqa: N802
        self._tick_timer.stop()
        for card in self.cards.values():
            self._release_mute(card)
        self._save()
        self.store.set_geometry(self.saveGeometry())
        self.engine.stop()
        self.watcher.stop()
        super().closeEvent(event)
