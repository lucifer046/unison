"""Render the main window to a PNG without user interaction (for design reviews / agents).

Usage:
    python tools/screenshot.py out.png                 # real devices, current theme
    python tools/screenshot.py out.png --fake          # demo devices, no hardware needed
    python tools/screenshot.py out.png --fake --light --running --width 760
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from PySide6.QtCore import QSettings, QTimer  # noqa: E402
from PySide6.QtWidgets import QApplication  # noqa: E402


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("out")
    ap.add_argument("--fake", action="store_true", help="use demo devices instead of hardware")
    ap.add_argument("--light", action="store_true")
    ap.add_argument("--running", action="store_true", help="press Start before capturing")
    ap.add_argument("--width", type=int, default=980)
    ap.add_argument("--height", type=int, default=720)
    args = ap.parse_args()

    from multiaudio.gui import app as gui_app
    from multiaudio.gui import theme
    from multiaudio.gui.main_window import MainWindow
    from multiaudio.gui.store import SettingsStore

    app = QApplication(sys.argv)
    app.setStyle("Fusion")
    app.setFont(gui_app._base_font())

    if args.fake:
        from multiaudio.devices import DeviceInfo, DeviceKind
        from tools.demo_backend import FakeBackend

        backend = FakeBackend(
            [
                DeviceInfo("wired", "Headphones (APEX66015MR)", DeviceKind.WIRED, is_default=True),
                DeviceInfo("bt", "Headphones (realme Buds T310)", DeviceKind.BLUETOOTH),
                DeviceInfo("bt2", "Headset (WH-1000XM4 Hands-Free)", DeviceKind.BLUETOOTH),
                DeviceInfo("spk", "Speakers (Realtek(R) Audio)", DeviceKind.SPEAKERS),
                DeviceInfo("hdmi", "LG ULTRAGEAR (NVIDIA High Definition Audio)", DeviceKind.HDMI),
            ],
            value=0.18,
        )
        backend.failing.add("hdmi")
    else:
        from multiaudio.backend import default_backend

        backend = default_backend()

    # Throwaway settings so screenshots never touch the user's saved setup.
    tmp_ini = Path(args.out).with_suffix(".ini")
    store = SettingsStore(QSettings(str(tmp_ini), QSettings.Format.IniFormat))
    themes = theme.ThemeManager()
    themes.changed.connect(lambda p: app.setStyleSheet(theme.build_stylesheet(p)))
    themes.set_palette(theme.LIGHT if args.light else theme.DARK)

    win = MainWindow(backend, themes, store)
    win.resize(args.width, args.height)
    win.show()

    def enable_some() -> None:
        mirrors = [c for c in win.cards.values() if not c.is_source]
        for i, card in enumerate(mirrors):
            if i in (0, 2, 3) or not args.fake:
                card.switch.setChecked(True)
        if "bt" in win.cards:
            win.cards["bt"].delay.set_value(0)
            win.cards["spk"].delay.set_value(140) if "spk" in win.cards else None
        if args.running:
            win._start()

    def grab() -> None:
        win.grab().save(args.out)
        print("saved", args.out)
        win.close()
        tmp_ini.unlink(missing_ok=True)
        app.quit()

    QTimer.singleShot(900, enable_some)
    QTimer.singleShot(2600, grab)
    app.exec()


if __name__ == "__main__":
    main()
