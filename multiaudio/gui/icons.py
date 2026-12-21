"""Vector icons drawn with QPainter on a 24x24 grid.

No emoji or icon fonts: these render identically on Windows, Linux and macOS
and recolour with the theme. Add an icon = add a ``_draw_<name>`` function.
"""

from __future__ import annotations

from collections.abc import Callable

from PySide6.QtCore import QPointF, QRectF, Qt
from PySide6.QtGui import QColor, QIcon, QPainter, QPainterPath, QPen, QPixmap

from ..devices import DeviceKind

Draw = Callable[[QPainter], None]


def _arc(p: QPainter, cx: float, cy: float, r: float, start: float, span: float) -> None:
    p.drawArc(QRectF(cx - r, cy - r, 2 * r, 2 * r), int(start * 16), int(span * 16))


def _draw_headphones(p: QPainter) -> None:
    path = QPainterPath()
    path.moveTo(4, 15)
    path.arcTo(QRectF(4, 4, 16, 18), 180, -180)
    p.drawPath(path)
    p.drawRoundedRect(QRectF(3, 14, 4.5, 7), 1.8, 1.8)
    p.drawRoundedRect(QRectF(16.5, 14, 4.5, 7), 1.8, 1.8)


def _draw_bluetooth(p: QPainter) -> None:
    pts = [
        QPointF(7, 7.5),
        QPointF(17, 16.5),
        QPointF(12, 21),
        QPointF(12, 3),
        QPointF(17, 7.5),
        QPointF(7, 16.5),
    ]
    p.drawPolyline(pts)


def _draw_speaker(p: QPainter) -> None:
    path = QPainterPath()
    path.moveTo(3.5, 9.5)
    for x, y in ((7.5, 9.5), (12.5, 5), (12.5, 19), (7.5, 14.5), (3.5, 14.5)):
        path.lineTo(x, y)
    path.closeSubpath()
    p.drawPath(path)
    _arc(p, 13, 12, 3.6, -50, 100)
    _arc(p, 13, 12, 7, -50, 100)


def _draw_monitor(p: QPainter) -> None:
    p.drawRoundedRect(QRectF(3, 4, 18, 12), 2, 2)
    p.drawLine(QPointF(12, 16), QPointF(12, 20))
    p.drawLine(QPointF(8, 20), QPointF(16, 20))


def _draw_usb(p: QPainter) -> None:
    p.drawRoundedRect(QRectF(7, 9, 10, 8), 2, 2)
    p.drawRect(QRectF(9, 4, 6, 5))
    p.drawLine(QPointF(12, 17), QPointF(12, 21))


def _draw_wave(p: QPainter) -> None:
    path = QPainterPath()
    path.moveTo(3, 12)
    path.cubicTo(6, 4, 9, 4, 12, 12)
    path.cubicTo(15, 20, 18, 20, 21, 12)
    p.drawPath(path)


def _draw_refresh(p: QPainter) -> None:
    _arc(p, 12, 12, 7, 60, 270)
    path = QPainterPath()
    path.moveTo(18.5, 3.8)
    path.lineTo(18.6, 8.6)
    path.lineTo(13.8, 8.4)
    p.drawPath(path)


def _draw_sun(p: QPainter) -> None:
    p.drawEllipse(QPointF(12, 12), 3.8, 3.8)
    for dx, dy in (
        (0, -1),
        (0, 1),
        (-1, 0),
        (1, 0),
        (0.7, 0.7),
        (-0.7, -0.7),
        (0.7, -0.7),
        (-0.7, 0.7),
    ):
        p.drawLine(QPointF(12 + dx * 6.8, 12 + dy * 6.8), QPointF(12 + dx * 8.8, 12 + dy * 8.8))


def _draw_moon(p: QPainter) -> None:
    outer = QPainterPath()
    outer.addEllipse(QPointF(12, 12), 8, 8)
    cut = QPainterPath()
    cut.addEllipse(QPointF(16.5, 8), 6.5, 6.5)
    p.drawPath(outer.subtracted(cut))


def _draw_sliders(p: QPainter) -> None:
    for y, x in ((6, 15), (12, 8), (18, 13)):
        p.drawLine(QPointF(4, y), QPointF(20, y))
        p.save()
        p.setBrush(p.pen().color())
        p.drawEllipse(QPointF(x, y), 2.2, 2.2)
        p.restore()


def _draw_play(p: QPainter) -> None:
    path = QPainterPath()
    path.moveTo(8, 5.5)
    path.lineTo(18.5, 12)
    path.lineTo(8, 18.5)
    path.closeSubpath()
    p.save()
    p.setBrush(p.pen().color())
    p.drawPath(path)
    p.restore()


def _draw_stop(p: QPainter) -> None:
    p.save()
    p.setBrush(p.pen().color())
    p.drawRoundedRect(QRectF(7, 7, 10, 10), 2, 2)
    p.restore()


def _draw_bell(p: QPainter) -> None:
    path = QPainterPath()
    path.moveTo(6, 17)
    path.lineTo(6, 11)
    path.cubicTo(6, 7, 8.5, 5, 12, 5)
    path.cubicTo(15.5, 5, 18, 7, 18, 11)
    path.lineTo(18, 17)
    path.lineTo(19.5, 18)
    path.lineTo(4.5, 18)
    path.closeSubpath()
    p.drawPath(path)
    _arc(p, 12, 19.5, 2, 180, 180)


def _draw_close(p: QPainter) -> None:
    p.drawLine(QPointF(7, 7), QPointF(17, 17))
    p.drawLine(QPointF(17, 7), QPointF(7, 17))


def _draw_info(p: QPainter) -> None:
    p.drawEllipse(QPointF(12, 12), 8.5, 8.5)
    p.drawLine(QPointF(12, 11), QPointF(12, 16.5))
    p.save()
    p.setBrush(p.pen().color())
    p.drawEllipse(QPointF(12, 7.8), 0.6, 0.6)
    p.restore()


def _draw_logo(p: QPainter) -> None:
    """Three output 'beams' fanning out from one source dot."""
    p.save()
    p.setBrush(p.pen().color())
    p.drawEllipse(QPointF(6, 12), 2.4, 2.4)
    p.restore()
    _arc(p, 6, 12, 6, -45, 90)
    _arc(p, 6, 12, 10.5, -42, 84)
    _arc(p, 6, 12, 15, -38, 76)


ICONS: dict[str, Draw] = {
    "headphones": _draw_headphones,
    "bluetooth": _draw_bluetooth,
    "speaker": _draw_speaker,
    "monitor": _draw_monitor,
    "usb": _draw_usb,
    "wave": _draw_wave,
    "refresh": _draw_refresh,
    "sun": _draw_sun,
    "moon": _draw_moon,
    "sliders": _draw_sliders,
    "play": _draw_play,
    "stop": _draw_stop,
    "bell": _draw_bell,
    "close": _draw_close,
    "info": _draw_info,
    "logo": _draw_logo,
}

KIND_ICONS = {
    DeviceKind.BLUETOOTH: "bluetooth",
    DeviceKind.WIRED: "headphones",
    DeviceKind.SPEAKERS: "speaker",
    DeviceKind.USB: "usb",
    DeviceKind.HDMI: "monitor",
    DeviceKind.VIRTUAL: "wave",
    DeviceKind.OTHER: "speaker",
}


def paint_icon(p: QPainter, name: str, rect: QRectF, color: QColor, stroke: float = 1.8) -> None:
    """Draw icon ``name`` scaled into ``rect``."""
    p.save()
    p.setRenderHint(QPainter.RenderHint.Antialiasing)
    p.translate(rect.topLeft())
    p.scale(rect.width() / 24.0, rect.height() / 24.0)
    pen = QPen(color, stroke)
    pen.setCapStyle(Qt.PenCapStyle.RoundCap)
    pen.setJoinStyle(Qt.PenJoinStyle.RoundJoin)
    p.setPen(pen)
    p.setBrush(Qt.BrushStyle.NoBrush)
    ICONS[name](p)
    p.restore()


def make_icon(name: str, color: str | QColor, size: int = 20, dpr: float = 2.0) -> QIcon:
    pm = QPixmap(int(size * dpr), int(size * dpr))
    pm.setDevicePixelRatio(dpr)
    pm.fill(Qt.GlobalColor.transparent)
    p = QPainter(pm)
    paint_icon(p, name, QRectF(0, 0, size, size), QColor(color))
    p.end()
    return QIcon(pm)


def app_icon(accent: str = "#7B8CFF", bg: str = "#161920") -> QIcon:
    icon = QIcon()
    for size in (16, 24, 32, 48, 64, 128, 256):
        pm = QPixmap(size, size)
        pm.fill(Qt.GlobalColor.transparent)
        p = QPainter(pm)
        p.setRenderHint(QPainter.RenderHint.Antialiasing)
        p.setPen(Qt.PenStyle.NoPen)
        p.setBrush(QColor(bg))
        p.drawRoundedRect(QRectF(0, 0, size, size), size * 0.24, size * 0.24)
        m = size * 0.16
        paint_icon(p, "logo", QRectF(m, m, size - 2 * m, size - 2 * m), QColor(accent), 2.4)
        p.end()
        icon.addPixmap(pm)
    return icon
