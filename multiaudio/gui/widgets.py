"""Reusable custom-painted widgets. They read colours from ``theme.current()``."""

from __future__ import annotations

from PySide6.QtCore import (
    Property,
    QEasingCurve,
    QPropertyAnimation,
    QRectF,
    QSize,
    Qt,
    Signal,
)
from PySide6.QtGui import QColor, QLinearGradient, QPainter, QPainterPath
from PySide6.QtWidgets import (
    QAbstractButton,
    QHBoxLayout,
    QLabel,
    QSizePolicy,
    QSlider,
    QSpinBox,
    QToolButton,
    QWidget,
)

from ..devices import DeviceKind
from . import theme
from .icons import KIND_ICONS, make_icon, paint_icon


def set_prop(widget: QWidget, name: str, value) -> None:  # noqa: ANN001
    """Set a dynamic property used by the stylesheet and re-polish."""
    if widget.property(name) == value:
        return
    widget.setProperty(name, value)
    widget.style().unpolish(widget)
    widget.style().polish(widget)


def label(text: str = "", role: str | None = None) -> QLabel:
    w = QLabel(text)
    if role:
        w.setProperty("role", role)
    return w


class ToggleSwitch(QAbstractButton):
    """iOS/Win11-style switch with an animated knob."""

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setCheckable(True)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
        self._pos = 0.0
        self._anim = QPropertyAnimation(self, b"knob", self)
        self._anim.setDuration(160)
        self._anim.setEasingCurve(QEasingCurve.Type.OutCubic)
        self.toggled.connect(self._animate)

    def sizeHint(self) -> QSize:  # noqa: N802
        return QSize(42, 24)

    def _get_knob(self) -> float:
        return self._pos

    def _set_knob(self, v: float) -> None:
        self._pos = v
        self.update()

    knob = Property(float, _get_knob, _set_knob)

    def setChecked(self, checked: bool) -> None:  # noqa: N802 - Qt API
        super().setChecked(checked)
        self._anim.stop()
        self._pos = 1.0 if checked else 0.0
        self.update()

    def _animate(self, checked: bool) -> None:
        self._anim.stop()
        self._anim.setStartValue(self._pos)
        self._anim.setEndValue(1.0 if checked else 0.0)
        self._anim.start()

    def paintEvent(self, _event) -> None:  # noqa: N802, ANN001
        p = theme.current()
        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)
        r = QRectF(1, 1, self.width() - 2, self.height() - 2)
        off, on = QColor(p.track), QColor(p.accent)
        t = self._pos
        track = QColor(
            int(off.red() + (on.red() - off.red()) * t),
            int(off.green() + (on.green() - off.green()) * t),
            int(off.blue() + (on.blue() - off.blue()) * t),
        )
        if not self.isEnabled():
            track.setAlpha(110)
        painter.setPen(Qt.PenStyle.NoPen)
        painter.setBrush(track)
        painter.drawRoundedRect(r, r.height() / 2, r.height() / 2)
        if self.hasFocus():
            painter.setPen(QColor(p.accent_hover))
            painter.setBrush(Qt.BrushStyle.NoBrush)
            painter.drawRoundedRect(r, r.height() / 2, r.height() / 2)
            painter.setPen(Qt.PenStyle.NoPen)
        d = r.height() - 6
        x = r.left() + 3 + (r.width() - d - 6) * t
        painter.setBrush(QColor(p.knob))
        painter.drawEllipse(QRectF(x, r.top() + 3, d, d))


class KindTile(QWidget):
    """Rounded square with the device-kind icon, tinted by kind."""

    def __init__(self, kind: DeviceKind, size: int = 40, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.kind = kind
        self.setFixedSize(size, size)

    def set_kind(self, kind: DeviceKind) -> None:
        self.kind = kind
        self.update()

    def paintEvent(self, _event) -> None:  # noqa: N802, ANN001
        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)
        color = theme.kind_color(self.kind)
        bg = QColor(color)
        bg.setAlpha(38 if theme.current().is_dark else 30)
        painter.setPen(Qt.PenStyle.NoPen)
        painter.setBrush(bg)
        s = self.width()
        painter.drawRoundedRect(QRectF(0, 0, s, s), s * 0.28, s * 0.28)
        m = s * 0.24
        paint_icon(painter, KIND_ICONS[self.kind], QRectF(m, m, s - 2 * m, s - 2 * m), color, 1.9)


class LevelBar(QWidget):
    """Horizontal level meter. ``channels=2`` draws two thin bars (L/R)."""

    def __init__(self, channels: int = 1, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.channels = channels
        self._levels = [0.0] * channels
        self.setFixedHeight(6 if channels == 1 else 14)
        self.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Fixed)

    def set_levels(self, *levels: float) -> None:
        levels = [max(0.0, min(1.0, v)) for v in levels[: self.channels]]
        if self.channels == 1 and len(levels) > 1:
            levels = [max(levels)]
        if any(abs(a - b) > 0.004 for a, b in zip(levels, self._levels, strict=False)):
            self._levels = levels
            self.update()

    def paintEvent(self, _event) -> None:  # noqa: N802, ANN001
        p = theme.current()
        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)
        n = self.channels
        gap = 4
        h = (self.height() - gap * (n - 1)) / n
        w = self.width()
        grad = QLinearGradient(0, 0, w, 0)
        grad.setColorAt(0.0, QColor(p.success))
        grad.setColorAt(0.68, QColor(p.success))
        grad.setColorAt(0.82, QColor(p.warning))
        grad.setColorAt(1.0, QColor(p.danger))
        for i, level in enumerate(self._levels):
            y = i * (h + gap)
            track = QPainterPath()
            track.addRoundedRect(QRectF(0, y, w, h), h / 2, h / 2)
            painter.fillPath(track, QColor(p.track))
            if level > 0.002:
                painter.save()
                painter.setClipPath(track)
                fill_w = max(h, w * level)
                fill = QPainterPath()
                fill.addRoundedRect(QRectF(0, y, fill_w, h), h / 2, h / 2)
                painter.fillPath(fill, grad)
                painter.restore()


class StatusLabel(QWidget):
    """Coloured dot + short text, e.g. ● Playing."""

    TONES = ("idle", "ok", "busy", "warn", "error")

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        lay = QHBoxLayout(self)
        lay.setContentsMargins(0, 0, 0, 0)
        lay.setSpacing(6)
        self._dot = _Dot(self)
        self._text = QLabel(self)
        self._text.setProperty("role", "muted")
        lay.addWidget(self._dot)
        lay.addWidget(self._text)
        self._tone = "idle"

    def set_status(self, text: str, tone: str = "idle", tooltip: str = "") -> None:
        if self._text.text() != text:
            self._text.setText(text)
        self.setToolTip(tooltip)
        if tone != self._tone:
            self._tone = tone
            self._dot.tone = tone
            self._dot.update()


class _Dot(QWidget):
    def __init__(self, parent: QWidget) -> None:
        super().__init__(parent)
        self.tone = "idle"
        self.setFixedSize(8, 8)

    def paintEvent(self, _event) -> None:  # noqa: N802, ANN001
        p = theme.current()
        color = {
            "idle": p.dim,
            "ok": p.success,
            "busy": p.accent,
            "warn": p.warning,
            "error": p.danger,
        }[self.tone]
        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing)
        painter.setPen(Qt.PenStyle.NoPen)
        painter.setBrush(QColor(color))
        painter.drawEllipse(QRectF(0, 0, 8, 8))


class ValueSlider(QWidget):
    """Slider + compact spin box kept in sync. Emits ``valueChanged(int)``."""

    valueChanged = Signal(int)

    def __init__(
        self,
        minimum: int,
        maximum: int,
        value: int,
        suffix: str,
        step: int = 1,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        lay = QHBoxLayout(self)
        lay.setContentsMargins(0, 0, 0, 0)
        lay.setSpacing(10)
        self.slider = QSlider(Qt.Orientation.Horizontal)
        self.slider.setRange(minimum, maximum)
        self.slider.setSingleStep(step)
        self.slider.setPageStep(step * 10)
        self.slider.setCursor(Qt.CursorShape.PointingHandCursor)
        self.spin = QSpinBox()
        self.spin.setRange(minimum, maximum)
        self.spin.setSingleStep(step)
        self.spin.setSuffix(suffix)
        self.spin.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
        self.spin.setButtonSymbols(QSpinBox.ButtonSymbols.NoButtons)
        self.spin.setFixedWidth(74)
        lay.addWidget(self.slider, 1)
        lay.addWidget(self.spin)
        self.slider.valueChanged.connect(self._from_slider)
        self.spin.valueChanged.connect(self._from_spin)
        self.set_value(value)

    def value(self) -> int:
        return self.slider.value()

    def set_value(self, v: int) -> None:
        self.slider.blockSignals(True)
        self.spin.blockSignals(True)
        self.slider.setValue(v)
        self.spin.setValue(v)
        self.slider.blockSignals(False)
        self.spin.blockSignals(False)

    def _from_slider(self, v: int) -> None:
        self.spin.blockSignals(True)
        self.spin.setValue(v)
        self.spin.blockSignals(False)
        self.valueChanged.emit(v)

    def _from_spin(self, v: int) -> None:
        self.slider.blockSignals(True)
        self.slider.setValue(v)
        self.slider.blockSignals(False)
        self.valueChanged.emit(v)


class IconButton(QToolButton):
    """Toolbar button with a themed vector icon."""

    def __init__(self, icon: str, tooltip: str, size: int = 18, parent: QWidget | None = None):
        super().__init__(parent)
        self._icon_name = icon
        self._size = size
        self.setToolTip(tooltip)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setIconSize(QSize(size, size))
        self.refresh_icon()

    def set_icon_name(self, name: str) -> None:
        self._icon_name = name
        self.refresh_icon()

    def refresh_icon(self) -> None:
        self.setIcon(make_icon(self._icon_name, theme.current().muted, self._size))


class ElidedLabel(QLabel):
    """Single-line label that ends with … instead of growing the layout."""

    def __init__(self, text: str = "", role: str | None = None, parent: QWidget | None = None):
        super().__init__(parent)
        if role:
            self.setProperty("role", role)
        self._full = text
        self.setSizePolicy(QSizePolicy.Policy.Ignored, QSizePolicy.Policy.Preferred)
        self.setMinimumWidth(40)
        self.setText(text)

    def setText(self, text: str) -> None:  # noqa: N802 - Qt API
        self._full = text
        self.setToolTip(text)
        self._elide()

    def resizeEvent(self, event) -> None:  # noqa: N802, ANN001
        super().resizeEvent(event)
        self._elide()

    def _elide(self) -> None:
        elided = self.fontMetrics().elidedText(
            self._full, Qt.TextElideMode.ElideRight, self.width()
        )
        super().setText(elided)
