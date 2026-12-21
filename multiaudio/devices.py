"""Output-device model and classification (Bluetooth / wired / speakers / ...).

Pure logic lives here so it can be unit-tested without audio hardware.
Talking to the OS audio stack happens in ``backend.py``; this module only
reads extra *hints* (Windows registry) that make classification reliable.
"""

from __future__ import annotations

import enum
import logging
import re
import sys
from dataclasses import dataclass

log = logging.getLogger(__name__)


class DeviceKind(str, enum.Enum):
    BLUETOOTH = "bluetooth"
    WIRED = "wired"
    USB = "usb"
    SPEAKERS = "speakers"
    HDMI = "hdmi"
    VIRTUAL = "virtual"
    OTHER = "other"

    @property
    def label(self) -> str:
        return _KIND_LABELS[self]


_KIND_LABELS = {
    DeviceKind.BLUETOOTH: "Bluetooth",
    DeviceKind.WIRED: "Wired",
    DeviceKind.USB: "USB",
    DeviceKind.SPEAKERS: "Speakers",
    DeviceKind.HDMI: "Display / HDMI",
    DeviceKind.VIRTUAL: "Virtual",
    DeviceKind.OTHER: "Output",
}


@dataclass(frozen=True)
class DeviceInfo:
    """One audio output device as the rest of the app sees it."""

    id: str
    name: str
    kind: DeviceKind = DeviceKind.OTHER
    channels: int = 2
    is_default: bool = False


@dataclass(frozen=True)
class PlatformHints:
    """Extra facts from the OS that beat guessing from the name.

    enumerator:  Windows bus driver of the endpoint, e.g. ``BTHENUM`` (Bluetooth),
                 ``USB``, ``HDAUDIO``, ``ROOT`` (virtual).
    form_factor: Windows ``EndpointFormFactor`` (1 speakers, 3 headphones,
                 5 headset, 7/8/9 digital & displays).
    """

    enumerator: str | None = None
    form_factor: int | None = None


# Windows EndpointFormFactor values
_FF_SPEAKERS = 1
_FF_LINE_LEVEL = 2
_FF_HEADPHONES = 3
_FF_HEADSET = 5
_FF_DIGITAL = {7, 8, 9}

_BT_NAME = re.compile(
    r"bluetooth|airpods|hands-free|\bbt\b|\bbuds?\b|freebuds|\btws\b|\bw[hf]-\d", re.I
)
_HDMI_NAME = re.compile(
    r"hdmi|displayport|digital output|spdif|s/pdif|nvidia output|\bdisplay\b", re.I
)
_VIRTUAL_NAME = re.compile(
    r"virtual|vb-audio|cable|voicemeeter|blackhole|soundflower|\bnull\b|dummy", re.I
)
_WIRED_NAME = re.compile(r"headphone|headset|earphone|line out|analog|3\.5", re.I)
_SPEAKER_NAME = re.compile(r"speaker", re.I)


def classify(name: str, device_id: str = "", hints: PlatformHints | None = None) -> DeviceKind:
    """Best-effort device kind. OS hints first, then device id, then name."""
    hints = hints or PlatformHints()
    enum_name = (hints.enumerator or "").upper()
    dev_id = device_id.lower()

    # 1. Bus/driver facts (Windows registry).
    if enum_name.startswith("BTH"):
        return DeviceKind.BLUETOOTH
    if enum_name == "USB":
        return DeviceKind.USB
    if enum_name in {"ROOT", "SWD"}:
        return DeviceKind.VIRTUAL

    # 2. Device id patterns (Linux PulseAudio/PipeWire sink names).
    if "bluez" in dev_id:
        return DeviceKind.BLUETOOTH
    if "hdmi" in dev_id or "displayport" in dev_id:
        return DeviceKind.HDMI
    if "usb" in dev_id:
        return DeviceKind.USB

    # 3. Name patterns that are unambiguous.
    if _BT_NAME.search(name):
        return DeviceKind.BLUETOOTH
    if _HDMI_NAME.search(name):
        return DeviceKind.HDMI
    if _VIRTUAL_NAME.search(name):
        return DeviceKind.VIRTUAL

    # 4. Windows form factor.
    ff = hints.form_factor
    if ff in (_FF_HEADPHONES, _FF_HEADSET, _FF_LINE_LEVEL):
        return DeviceKind.WIRED
    if ff == _FF_SPEAKERS:
        return DeviceKind.SPEAKERS
    if ff in _FF_DIGITAL:
        return DeviceKind.HDMI

    # 5. Generic name words.
    if _WIRED_NAME.search(name):
        return DeviceKind.WIRED
    if _SPEAKER_NAME.search(name):
        return DeviceKind.SPEAKERS
    return DeviceKind.OTHER


_GENERIC_ENDPOINT = re.compile(
    r"^(speakers?|headphones?|headset|earphones?|digital (output|audio)|line( out)?|"
    r"hands-free.*|stereo|output|realtek.*|spdif.*)$",
    re.I,
)
_WIN_NAME = re.compile(r"^(?P<endpoint>[^()]+?)\s*\((?P<product>.+)\)\s*$")


def pretty_name(name: str) -> tuple[str, str]:
    """Split ``"Headphones (realme Buds T310)"`` into ``("realme Buds T310", "Headphones")``.

    Windows names endpoints ``<endpoint type> (<product>)``; the product is the
    part people recognise. Names without that pattern come back unchanged.
    """
    m = _WIN_NAME.match(name)
    if not m:
        return name, ""
    endpoint, product = m.group("endpoint").strip(), m.group("product").strip()
    if not _GENERIC_ENDPOINT.search(endpoint):
        # HDMI/DP: "LG ULTRAGEAR (NVIDIA High Definition Audio)" -> the monitor is the name.
        return endpoint, product
    return product, endpoint


# --------------------------------------------------------------------------- Windows hints

_MMDEV_RENDER = r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render"
_PKEY_ENUMERATOR = "{a45c254e-df1c-4efd-8020-67d146a850e0},24"
_PKEY_FORM_FACTOR = "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},0"


def windows_hints(device_id: str) -> PlatformHints:
    """Read enumerator + form factor for a WASAPI endpoint id from the registry.

    Endpoint ids look like ``{0.0.0.00000000}.{17140d01-...}``; the registry
    key is the trailing GUID. Returns empty hints on any failure.
    """
    if sys.platform != "win32" or "}." not in device_id:
        return PlatformHints()
    try:
        import winreg

        guid = device_id.split("}.", 1)[1]
        path = rf"{_MMDEV_RENDER}\{guid}\Properties"
        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, path) as key:
            enumerator = _reg_value(winreg, key, _PKEY_ENUMERATOR)
            form_factor = _reg_value(winreg, key, _PKEY_FORM_FACTOR)
        return PlatformHints(
            enumerator=str(enumerator) if enumerator is not None else None,
            form_factor=int(form_factor) if isinstance(form_factor, int) else None,
        )
    except OSError as exc:
        log.debug("No registry hints for %s: %s", device_id, exc)
        return PlatformHints()


def _reg_value(winreg, key, name: str):  # noqa: ANN001 - winreg types are platform-only
    try:
        return winreg.QueryValueEx(key, name)[0]
    except OSError:
        return None


def platform_hints(device_id: str) -> PlatformHints:
    """Hints for the current OS (only Windows has extra data today)."""
    return windows_hints(device_id) if sys.platform == "win32" else PlatformHints()
