//! Output-device model and classification (Bluetooth / wired / speakers / ...).
//!
//! Pure logic: no OS calls, fully unit-tested. The backend supplies
//! [`PlatformHints`] (Windows registry facts, Linux sink facts) that make classification reliable.

use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeviceKind {
    Bluetooth,
    Wired,
    Usb,
    Speakers,
    Hdmi,
    Virtual,
    Other,
}

impl DeviceKind {
    pub fn label(self) -> &'static str {
        match self {
            DeviceKind::Bluetooth => "Bluetooth",
            DeviceKind::Wired => "Wired",
            DeviceKind::Usb => "USB",
            DeviceKind::Speakers => "Speakers",
            DeviceKind::Hdmi => "Display / HDMI",
            DeviceKind::Virtual => "Virtual",
            DeviceKind::Other => "Output",
        }
    }

    /// Sort order in the UI.
    pub fn rank(self) -> u8 {
        match self {
            DeviceKind::Bluetooth => 0,
            DeviceKind::Wired => 1,
            DeviceKind::Usb => 2,
            DeviceKind::Speakers => 3,
            DeviceKind::Hdmi => 4,
            DeviceKind::Other => 5,
            DeviceKind::Virtual => 6,
        }
    }

    /// Stable id used by the UI for icons/colours.
    pub fn key(self) -> &'static str {
        match self {
            DeviceKind::Bluetooth => "bluetooth",
            DeviceKind::Wired => "wired",
            DeviceKind::Usb => "usb",
            DeviceKind::Speakers => "speakers",
            DeviceKind::Hdmi => "hdmi",
            DeviceKind::Virtual => "virtual",
            DeviceKind::Other => "other",
        }
    }
}

/// One audio output device as the rest of the app sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub channels: u16,
    pub is_default: bool,
}

/// Extra facts from the OS that beat guessing from the name.
///
/// * `enumerator`: Windows bus driver, e.g. `BTHENUM` (Bluetooth), `USB`, `HDAUDIO`, `ROOT`.
/// * `form_factor`: Windows `EndpointFormFactor` (1 speakers, 3 headphones, 5 headset, 7/8/9 digital).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlatformHints {
    pub enumerator: Option<String>,
    pub form_factor: Option<u32>,
}

fn re(p: &str) -> Regex {
    Regex::new(&format!("(?i){p}")).expect("valid regex")
}

static BT_NAME: LazyLock<Regex> =
    LazyLock::new(|| re(r"bluetooth|airpods|hands-free|\bbt\b|\bbuds?\b|freebuds|\btws\b|\bw[hf]-\d"));
static HDMI_NAME: LazyLock<Regex> =
    LazyLock::new(|| re(r"hdmi|displayport|digital output|spdif|s/pdif|nvidia output|\bdisplay\b"));
static VIRTUAL_NAME: LazyLock<Regex> =
    LazyLock::new(|| re(r"virtual|vb-audio|cable|voicemeeter|blackhole|soundflower|\bnull\b|dummy"));
static WIRED_NAME: LazyLock<Regex> = LazyLock::new(|| re(r"headphone|headset|earphone|line out|analog|3\.5"));
static SPEAKER_NAME: LazyLock<Regex> = LazyLock::new(|| re(r"speaker"));

/// Best-effort device kind: OS hints first, then the device id, then the name.
pub fn classify(name: &str, device_id: &str, hints: &PlatformHints) -> DeviceKind {
    let enumerator = hints.enumerator.as_deref().unwrap_or("").to_ascii_uppercase();
    let id = device_id.to_ascii_lowercase();

    // 1. Bus / driver facts (Windows registry).
    if enumerator.starts_with("BTH") {
        return DeviceKind::Bluetooth;
    }
    if enumerator == "USB" {
        return DeviceKind::Usb;
    }
    if enumerator == "ROOT" || enumerator == "SWD" {
        return DeviceKind::Virtual;
    }
    // 2. Device id patterns (Linux PulseAudio / PipeWire sink names).
    if id.contains("bluez") {
        return DeviceKind::Bluetooth;
    }
    if id.contains("hdmi") || id.contains("displayport") {
        return DeviceKind::Hdmi;
    }
    if id.contains("usb") {
        return DeviceKind::Usb;
    }
    // 3. Unambiguous names.
    if BT_NAME.is_match(name) {
        return DeviceKind::Bluetooth;
    }
    if HDMI_NAME.is_match(name) {
        return DeviceKind::Hdmi;
    }
    if VIRTUAL_NAME.is_match(name) {
        return DeviceKind::Virtual;
    }
    // 4. Windows form factor.
    match hints.form_factor {
        Some(2 | 3 | 5) => return DeviceKind::Wired,
        Some(1) => return DeviceKind::Speakers,
        Some(7..=9) => return DeviceKind::Hdmi,
        _ => {}
    }
    // 5. Generic words.
    if WIRED_NAME.is_match(name) {
        return DeviceKind::Wired;
    }
    if SPEAKER_NAME.is_match(name) {
        return DeviceKind::Speakers;
    }
    DeviceKind::Other
}

static GENERIC_ENDPOINT: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(speakers?|headphones?|headset|earphones?|digital (output|audio)|line( out)?|hands-free.*|stereo|output|realtek.*|spdif.*)$",
    )
});
static WIN_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?P<endpoint>[^()]+?)\s*\((?P<product>.+)\)\s*$").unwrap());

/// Split `"Headphones (Aurora Buds 2)"` into `("Aurora Buds 2", "Headphones")`.
///
/// Windows names endpoints `<endpoint type> (<product>)`; the product is what people
/// recognise. For HDMI the endpoint is the monitor name, so that one is kept as title.
pub fn pretty_name(name: &str) -> (String, String) {
    let Some(c) = WIN_NAME.captures(name) else {
        return (name.to_string(), String::new());
    };
    let endpoint = c["endpoint"].trim().to_string();
    let product = c["product"].trim().to_string();
    if GENERIC_ENDPOINT.is_match(&endpoint) {
        (product, endpoint)
    } else {
        (endpoint, product)
    }
}

static CHIP_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)realtek|high definition audio|nvidia|intel|\bamd\b|conexant|cirrus|smart sound|usb audio|audio device|\(r\)|audio controller|built-in audio")
        .unwrap()
});

/// What a person would call the device, plus a quiet second line.
///
/// "Speakers (Realtek(R) Audio)" -> ("Speakers", "Realtek Audio"): the chip name says nothing.
/// "Headphones (Aurora Buds 2)" -> ("Aurora Buds 2", "Bluetooth · Headphones").
pub fn display_name(name: &str, kind: DeviceKind) -> (String, String) {
    let (product, endpoint) = pretty_name(name);
    let clean = |s: &str| {
        s.replace("(R)", "")
            .replace("(TM)", "")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    if !endpoint.is_empty() && GENERIC_ENDPOINT.is_match(&endpoint) && CHIP_NAME.is_match(&product) {
        return (endpoint, clean(&product));
    }
    let kind_word = match kind {
        DeviceKind::Bluetooth => Some("Bluetooth"),
        DeviceKind::Hdmi => Some("HDMI"),
        DeviceKind::Usb => Some("USB"),
        DeviceKind::Virtual => Some("Virtual"),
        _ => None,
    };
    let detail = clean(&endpoint);
    let sub = [kind_word.unwrap_or(""), detail.as_str()]
        .iter()
        .filter(|s| !s.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" · ");
    (product, sub)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(e: &str, ff: u32) -> PlatformHints {
        PlatformHints {
            enumerator: Some(e.into()),
            form_factor: Some(ff),
        }
    }

    #[test]
    fn classify_uses_hints_then_ids_then_names() {
        use DeviceKind::*;
        let none = PlatformHints::default();
        let cases: Vec<(&str, &str, PlatformHints, DeviceKind)> = vec![
            ("Headphones (Aurora Buds 2)", "", h("BTHENUM", 3), Bluetooth),
            ("Headset (WH-1000XM4 Hands-Free)", "", h("BTHHFENUM", 5), Bluetooth),
            ("Headphones (Studio One)", "", h("ACP", 3), Wired),
            ("Speakers (Realtek(R) Audio)", "", h("HDAUDIO", 1), Speakers),
            (
                "NVIDIA Output (NVIDIA High Definition Audio)",
                "",
                h("HDAUDIO", 9),
                Hdmi,
            ),
            ("Speakers (USB Audio Device)", "", h("USB", 1), Usb),
            ("CABLE Input (VB-Audio Virtual Cable)", "", h("ROOT", 9), Virtual),
            ("Galaxy Buds2", "bluez_output.AA_BB.1", none.clone(), Bluetooth),
            (
                "HDA Intel HDMI",
                "alsa_output.pci-0000_00_1f.3.hdmi-stereo",
                none.clone(),
                Hdmi,
            ),
            (
                "Built-in Audio Analog Stereo",
                "alsa_output.pci.analog-stereo",
                none.clone(),
                Wired,
            ),
            ("AirPods Pro", "", none.clone(), Bluetooth),
            ("MacBook Pro Speakers", "", none.clone(), Speakers),
            ("External Headphones", "", none.clone(), Wired),
            ("Subtitle Mixer", "", none.clone(), Other),
        ];
        for (name, id, hints, want) in cases {
            assert_eq!(classify(name, id, &hints), want, "{name}");
        }
    }

    #[test]
    fn pretty_names() {
        let p = |s: &str| pretty_name(s);
        assert_eq!(
            p("Headphones (Aurora Buds 2)"),
            ("Aurora Buds 2".into(), "Headphones".into())
        );
        assert_eq!(
            p("Speakers (Realtek(R) Audio)"),
            ("Realtek(R) Audio".into(), "Speakers".into())
        );
        assert_eq!(
            p("LG ULTRAGEAR (NVIDIA High Definition Audio)"),
            ("LG ULTRAGEAR".into(), "NVIDIA High Definition Audio".into())
        );
        assert_eq!(p("AirPods Pro"), ("AirPods Pro".into(), String::new()));
    }

    #[test]
    fn display_names() {
        use DeviceKind::*;
        let d = |s: &str, k| display_name(s, k);
        assert_eq!(
            d("Speakers (Realtek(R) Audio)", Speakers),
            ("Speakers".into(), "Realtek Audio".into())
        );
        assert_eq!(
            d("Headphones (Realtek(R) Audio)", Wired),
            ("Headphones".into(), "Realtek Audio".into())
        );
        assert_eq!(
            d("Speakers (Ryzen HD Audio Controller)", Speakers),
            ("Speakers".into(), "Ryzen HD Audio Controller".into())
        );
        assert_eq!(
            d("Headphones (Aurora Buds 2)", Bluetooth),
            ("Aurora Buds 2".into(), "Bluetooth · Headphones".into())
        );
        assert_eq!(
            d("LG ULTRAGEAR (NVIDIA High Definition Audio)", Hdmi),
            ("LG ULTRAGEAR".into(), "HDMI · NVIDIA High Definition Audio".into())
        );
        assert_eq!(
            d("Headphones (Studio One)", Wired),
            ("Studio One".into(), "Headphones".into())
        );
        assert_eq!(d("AirPods Pro", Bluetooth), ("AirPods Pro".into(), "Bluetooth".into()));
    }
}
