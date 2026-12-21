"""Design tokens + Qt stylesheet. One place to retheme the whole app.

All colours come from a ``Palette``; custom-painted widgets read
``theme.current()`` in their ``paintEvent`` so a theme switch is just
``ThemeManager.set_mode(...)``.
"""

from __future__ import annotations

from dataclasses import dataclass

from PySide6.QtCore import QObject, Signal
from PySide6.QtGui import QColor

from ..devices import DeviceKind


@dataclass(frozen=True)
class Palette:
    name: str
    bg: str
    surface: str
    surface2: str
    hover: str
    border: str
    border_strong: str
    text: str
    muted: str
    dim: str
    accent: str
    accent_hover: str
    accent_pressed: str
    on_accent: str
    success: str
    warning: str
    danger: str
    track: str
    knob: str

    @property
    def is_dark(self) -> bool:
        return self.name == "dark"


DARK = Palette(
    name="dark",
    bg="#0E1014",
    surface="#161920",
    surface2="#1D2129",
    hover="#232833",
    border="#252A34",
    border_strong="#343B48",
    text="#E9ECF2",
    muted="#A0A8B7",
    dim="#6C7484",
    accent="#7B8CFF",
    accent_hover="#909EFF",
    accent_pressed="#6676F2",
    on_accent="#0B0D18",
    success="#3DD68C",
    warning="#F4B740",
    danger="#F2636D",
    track="#2A303C",
    knob="#F4F6FA",
)

LIGHT = Palette(
    name="light",
    bg="#F4F5F8",
    surface="#FFFFFF",
    surface2="#F0F2F6",
    hover="#E8EBF1",
    border="#E2E5EB",
    border_strong="#CDD2DB",
    text="#151821",
    muted="#555D6D",
    dim="#8A92A2",
    accent="#4F5FE8",
    accent_hover="#6170F0",
    accent_pressed="#3F4ED6",
    on_accent="#FFFFFF",
    success="#13A46B",
    warning="#C98400",
    danger="#D93A47",
    track="#DCE0E7",
    knob="#FFFFFF",
)

# Icon tint per device kind (same hue in both themes, tuned for contrast).
KIND_COLORS = {
    DeviceKind.BLUETOOTH: ("#5AA9FF", "#1F7AE0"),
    DeviceKind.WIRED: ("#B992FF", "#7B4FE0"),
    DeviceKind.SPEAKERS: ("#3DD6C4", "#0F9C8C"),
    DeviceKind.USB: ("#F4B740", "#B87800"),
    DeviceKind.HDMI: ("#FF8F6B", "#D9552E"),
    DeviceKind.VIRTUAL: ("#A0A8B7", "#6C7484"),
    DeviceKind.OTHER: ("#A0A8B7", "#6C7484"),
}

_current: Palette = DARK


def current() -> Palette:
    return _current


def kind_color(kind: DeviceKind) -> QColor:
    dark, light = KIND_COLORS.get(kind, KIND_COLORS[DeviceKind.OTHER])
    return QColor(dark if _current.is_dark else light)


def alpha(color: str, a: float) -> str:
    c = QColor(color)
    return f"rgba({c.red()},{c.green()},{c.blue()},{int(a * 255)})"


class ThemeManager(QObject):
    changed = Signal(object)  # Palette

    def set_palette(self, palette: Palette) -> None:
        global _current
        _current = palette
        self.changed.emit(palette)

    def toggle(self) -> None:
        self.set_palette(LIGHT if _current.is_dark else DARK)


def build_stylesheet(p: Palette) -> str:
    return f"""
QWidget#root, QWidget#scrollBody {{ background: {p.bg}; }}
QWidget {{ color: {p.text}; }}
QLabel {{ background: transparent; }}

QLabel[role="title"] {{ font-size: 15pt; font-weight: 700; }}
QLabel[role="subtitle"] {{ color: {p.muted}; }}
QLabel[role="section"] {{ color: {p.dim}; font-size: 8.5pt; font-weight: 700; }}
QLabel[role="count"] {{ color: {p.dim}; }}
QLabel[role="muted"] {{ color: {p.muted}; }}
QLabel[role="hint"] {{ color: {p.dim}; font-size: 8.5pt; }}
QLabel[role="field"] {{ color: {p.muted}; }}
QLabel[role="cardTitle"] {{ font-size: 10.5pt; font-weight: 600; }}
QLabel[role="chip"] {{
    background: {p.surface2}; color: {p.muted}; border: 1px solid {p.border};
    border-radius: 9px; padding: 1px 8px; font-size: 8.5pt; font-weight: 600;
}}
QLabel[role="chipAccent"] {{
    background: {alpha(p.accent, 0.14)}; color: {p.accent}; border: 1px solid {alpha(p.accent, 0.40)};
    border-radius: 9px; padding: 1px 8px; font-size: 8.5pt; font-weight: 600;
}}
QLabel[role="emptyTitle"] {{ font-size: 11pt; font-weight: 600; }}

QFrame[role="card"] {{
    background: {p.surface}; border: 1px solid {p.border}; border-radius: 14px;
}}
QFrame[role="card"][active="true"] {{ border: 1px solid {alpha(p.accent, 0.55)}; }}
QFrame[role="card"][error="true"] {{ border: 1px solid {alpha(p.danger, 0.6)}; }}
QFrame[role="emptyCard"] {{
    background: transparent; border: 1px dashed {p.border_strong}; border-radius: 14px;
}}
QFrame[role="banner"] {{
    background: {alpha(p.warning, 0.10)}; border: 1px solid {alpha(p.warning, 0.35)};
    border-radius: 12px;
}}
QFrame[role="banner"][tone="danger"] {{
    background: {alpha(p.danger, 0.10)}; border: 1px solid {alpha(p.danger, 0.40)};
}}
QFrame#header {{ background: {p.bg}; }}
QFrame[role="pill"] {{
    background: {p.surface}; border: 1px solid {p.border}; border-radius: 15px;
}}
QFrame#footer {{ background: {p.surface}; border-top: 1px solid {p.border}; }}

QPushButton {{
    background: {p.surface2}; color: {p.text}; border: 1px solid {p.border};
    border-radius: 9px; padding: 6px 14px; font-weight: 600;
}}
QPushButton:hover {{ background: {p.hover}; border-color: {p.border_strong}; }}
QPushButton:pressed {{ background: {p.border}; }}
QPushButton:disabled {{ color: {p.dim}; background: {p.surface2}; border-color: {p.border}; }}
QPushButton:focus {{ border-color: {p.accent}; }}
QPushButton[variant="primary"] {{
    background: {p.accent}; color: {p.on_accent}; border: 1px solid {p.accent};
    border-radius: 11px; padding: 10px 22px; font-size: 10.5pt; font-weight: 700;
}}
QPushButton[variant="primary"]:hover {{ background: {p.accent_hover}; border-color: {p.accent_hover}; }}
QPushButton[variant="primary"]:pressed {{ background: {p.accent_pressed}; }}
QPushButton[variant="primary"]:disabled {{
    background: {p.surface2}; color: {p.dim}; border-color: {p.border};
}}
QPushButton[variant="stop"] {{
    background: {alpha(p.danger, 0.12)}; color: {p.danger}; border: 1px solid {alpha(p.danger, 0.45)};
    border-radius: 11px; padding: 10px 22px; font-size: 10.5pt; font-weight: 700;
}}
QPushButton[variant="stop"]:hover {{ background: {alpha(p.danger, 0.20)}; }}
QPushButton[variant="ghost"] {{
    background: transparent; border: 1px solid transparent; color: {p.muted}; padding: 5px 10px;
}}
QPushButton[variant="ghost"]:hover {{ background: {p.surface2}; color: {p.text}; }}
QPushButton[variant="ghost"]:disabled {{ color: {p.dim}; background: transparent; }}

QToolButton {{ background: transparent; border: 1px solid transparent; border-radius: 9px; padding: 6px; }}
QToolButton:hover {{ background: {p.surface2}; border-color: {p.border}; }}
QToolButton:pressed {{ background: {p.hover}; }}

QSlider {{ min-height: 20px; }}
QSlider::groove:horizontal {{ height: 4px; background: {p.track}; border-radius: 2px; }}
QSlider::sub-page:horizontal {{ background: {p.accent}; border-radius: 2px; }}
QSlider::handle:horizontal {{
    background: {p.knob}; width: 14px; height: 14px; margin: -6px 0;
    border-radius: 8px; border: 1px solid {p.border_strong};
}}
QSlider::handle:horizontal:hover {{ border: 2px solid {p.accent}; }}
QSlider::sub-page:horizontal:disabled {{ background: {p.border_strong}; }}
QSlider::handle:horizontal:disabled {{ background: {p.track}; border-color: {p.border}; }}

QSpinBox {{
    background: {p.surface2}; color: {p.text}; border: 1px solid {p.border};
    border-radius: 7px; padding: 3px 8px; min-width: 58px; font-weight: 600;
    selection-background-color: {alpha(p.accent, 0.35)};
}}
QSpinBox:focus {{ border-color: {p.accent}; }}
QSpinBox:disabled {{ color: {p.dim}; }}
QSpinBox::up-button, QSpinBox::down-button {{ width: 0; border: none; }}

QScrollArea {{ background: transparent; border: none; }}
QScrollBar:vertical {{ background: transparent; width: 10px; margin: 4px 2px; }}
QScrollBar::handle:vertical {{ background: {p.border_strong}; border-radius: 3px; min-height: 36px; }}
QScrollBar::handle:vertical:hover {{ background: {p.dim}; }}
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical {{ height: 0; }}
QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical {{ background: none; }}

QToolTip {{
    background: {p.surface2}; color: {p.text}; border: 1px solid {p.border_strong};
    padding: 6px 8px; border-radius: 6px;
}}
"""
