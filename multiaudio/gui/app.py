"""Create the QApplication, apply the theme and show the main window."""

from __future__ import annotations

import logging
import sys

from PySide6.QtCore import Qt
from PySide6.QtGui import QFont, QGuiApplication
from PySide6.QtWidgets import QApplication

from .. import APP_NAME
from ..backend import AudioBackend
from . import platform, theme
from .icons import app_icon
from .store import SettingsStore


def _initial_palette(store: SettingsStore) -> theme.Palette:
    saved = store.theme()
    if saved in ("dark", "light"):
        return theme.DARK if saved == "dark" else theme.LIGHT
    try:  # follow the OS (Qt >= 6.5)
        if QGuiApplication.styleHints().colorScheme() == Qt.ColorScheme.Light:
            return theme.LIGHT
    except AttributeError:
        pass
    return theme.DARK


def _base_font() -> QFont:
    font = QApplication.font()
    if platform.IS_WINDOWS:
        # Segoe UI Variable ships with Windows 11; plain Segoe UI elsewhere.
        families = ("Segoe UI Variable Text", "Segoe UI")
        font.setFamilies(list(families))
    font.setPointSizeF(10)
    font.setHintingPreference(QFont.HintingPreference.PreferNoHinting)
    return font


def run_gui(backend: AudioBackend | None = None) -> int:
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(name)s: %(message)s")
    platform.set_app_id()
    QApplication.setHighDpiScaleFactorRoundingPolicy(
        Qt.HighDpiScaleFactorRoundingPolicy.PassThrough
    )
    app = QApplication.instance() or QApplication(sys.argv)
    app.setApplicationName(APP_NAME)
    app.setOrganizationName("MultiAudio")
    app.setStyle("Fusion")  # identical base look on every OS; the stylesheet does the rest
    app.setFont(_base_font())
    app.setWindowIcon(app_icon())

    # The audio backend must be created after QApplication (Qt sets up COM first on Windows).
    if backend is None:
        from ..backend import default_backend

        backend = default_backend()

    from .main_window import MainWindow

    store = SettingsStore()
    themes = theme.ThemeManager()
    themes.changed.connect(lambda p: app.setStyleSheet(theme.build_stylesheet(p)))
    themes.set_palette(_initial_palette(store))

    window = MainWindow(backend, themes, store)
    window.show()
    return app.exec()
