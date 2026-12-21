"""Per-OS polish and helpers. Keep every ``sys.platform`` check for the GUI in this file.

Windows: dark/coloured title bar (DWM), taskbar app id, ms-settings link.
Linux:   opens pavucontrol / GNOME / KDE sound settings.   (TODO: tune on a Linux box)
macOS:   opens System Settings > Sound; loopback needs BlackHole.
"""

from __future__ import annotations

import ctypes
import shutil
import sys

from PySide6.QtCore import QProcess, QUrl
from PySide6.QtGui import QColor, QDesktopServices
from PySide6.QtWidgets import QWidget

APP_ID = "MultiAudio.Mirror"

IS_WINDOWS = sys.platform == "win32"
IS_MAC = sys.platform == "darwin"
IS_LINUX = sys.platform.startswith("linux")


def set_app_id() -> None:
    """Group the taskbar button under our own icon instead of python.exe."""
    if IS_WINDOWS:
        try:
            ctypes.windll.shell32.SetCurrentProcessExplicitAppUserModelID(APP_ID)
        except (AttributeError, OSError):
            pass


def style_title_bar(window: QWidget, dark: bool, caption_hex: str, border_hex: str) -> None:
    """Match the native title bar to the theme (Windows 10 20H1+ / Windows 11)."""
    if not IS_WINDOWS:
        return
    try:
        hwnd = int(window.winId())
        dwm = ctypes.windll.dwmapi
        val = ctypes.c_int(1 if dark else 0)
        for attr in (20, 19):  # DWMWA_USE_IMMERSIVE_DARK_MODE (new, old ids)
            if dwm.DwmSetWindowAttribute(hwnd, attr, ctypes.byref(val), 4) == 0:
                break
        for attr, hex_color in ((35, caption_hex), (34, border_hex)):  # caption, border (Win11)
            c = QColor(hex_color)
            colorref = ctypes.c_uint(c.red() | (c.green() << 8) | (c.blue() << 16))
            dwm.DwmSetWindowAttribute(hwnd, attr, ctypes.byref(colorref), 4)
    except (AttributeError, OSError):
        pass


def open_sound_settings() -> bool:
    """Open the OS page where the default output device is chosen."""
    if IS_WINDOWS:
        return QDesktopServices.openUrl(QUrl("ms-settings:sound"))
    if IS_MAC:
        return QDesktopServices.openUrl(
            QUrl("x-apple.systempreferences:com.apple.Sound-Settings.extension")
        )
    for cmd, args in (
        ("pavucontrol", []),
        ("gnome-control-center", ["sound"]),
        ("systemsettings", ["kcm_pulseaudio"]),
    ):
        if shutil.which(cmd):
            return QProcess.startDetached(cmd, args)[0]
    return False


def system_name() -> str:
    return "Windows" if IS_WINDOWS else "macOS" if IS_MAC else "Linux"


def default_device_tip() -> str:
    where = {
        "Windows": "Settings › System › Sound",
        "macOS": "System Settings › Sound",
        "Linux": "your sound settings",
    }[system_name()]
    return where
