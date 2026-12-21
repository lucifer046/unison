import pytest

from multiaudio.devices import DeviceKind, PlatformHints, classify


@pytest.mark.parametrize(
    ("name", "dev_id", "hints", "kind"),
    [
        # Windows: registry hints win over the name
        ("Headphones (realme Buds T310)", "", PlatformHints("BTHENUM", 3), DeviceKind.BLUETOOTH),
        (
            "Headset (WH-1000XM4 Hands-Free)",
            "",
            PlatformHints("BTHHFENUM", 5),
            DeviceKind.BLUETOOTH,
        ),
        ("Headphones (APEX66015MR)", "", PlatformHints("ACP", 3), DeviceKind.WIRED),
        ("Speakers (Realtek(R) Audio)", "", PlatformHints("HDAUDIO", 1), DeviceKind.SPEAKERS),
        (
            "NVIDIA Output (NVIDIA High Definition Audio)",
            "",
            PlatformHints("HDAUDIO", 9),
            DeviceKind.HDMI,
        ),
        ("Speakers (USB Audio Device)", "", PlatformHints("USB", 1), DeviceKind.USB),
        ("CABLE Input (VB-Audio Virtual Cable)", "", PlatformHints("ROOT", 9), DeviceKind.VIRTUAL),
        # Linux: sink ids
        ("Galaxy Buds2", "bluez_output.AA_BB.1", None, DeviceKind.BLUETOOTH),
        ("HDA Intel HDMI", "alsa_output.pci-0000_00_1f.3.hdmi-stereo", None, DeviceKind.HDMI),
        (
            "Built-in Audio Analog Stereo",
            "alsa_output.pci-0000_00_1f.3.analog-stereo",
            None,
            DeviceKind.WIRED,
        ),
        # macOS / no hints: name only
        ("AirPods Pro", "", None, DeviceKind.BLUETOOTH),
        ("MacBook Pro Speakers", "", None, DeviceKind.SPEAKERS),
        ("External Headphones", "", None, DeviceKind.WIRED),
        ("Subtitle Mixer", "", None, DeviceKind.OTHER),  # 'bt' inside a word is not Bluetooth
    ],
)
def test_classify(name, dev_id, hints, kind):
    assert classify(name, dev_id, hints) is kind


@pytest.mark.parametrize(
    ("raw", "expected"),
    [
        ("Headphones (realme Buds T310)", ("realme Buds T310", "Headphones")),
        ("Speakers (Realtek(R) Audio)", ("Realtek(R) Audio", "Speakers")),
        ("AirPods Pro", ("AirPods Pro", "")),
        (
            "LG ULTRAGEAR (NVIDIA High Definition Audio)",
            ("LG ULTRAGEAR", "NVIDIA High Definition Audio"),
        ),
        ("Built-in Audio Analog Stereo", ("Built-in Audio Analog Stereo", "")),
    ],
)
def test_pretty_name(raw, expected):
    from multiaudio.devices import pretty_name

    assert pretty_name(raw) == expected
