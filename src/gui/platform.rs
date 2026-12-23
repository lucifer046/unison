//! All per-OS GUI code: fonts, title-bar colour, dark-mode default, config folder,
//! "open sound settings", console attach. Keep `cfg(...)` checks out of other GUI files.

use std::path::PathBuf;

pub fn font_family() -> &'static str {
    if cfg!(windows) {
        "Segoe UI"
    } else if cfg!(target_os = "macos") {
        "SF Pro Text"
    } else {
        "" // toolkit default (Cantarell / Noto / DejaVu ...)
    }
}

pub fn config_file() -> PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    let base = base.unwrap_or_else(std::env::temp_dir);
    let folder = if cfg!(target_os = "linux") {
        "unison-audio"
    } else {
        "Unison Audio"
    };
    let file = base.join(folder).join("settings.json");
    // Earlier names of the app, newest first: carry the settings over once.
    let old = ["Unison", "MultiAudio"]
        .map(|name| base.join(name).join("settings.json"))
        .into_iter()
        .find(|f| f.exists());
    if let Some(old) = old
        && !file.exists()
    {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::copy(&old, &file);
    }
    file
}

/// The OS app theme (dark unless the OS says light).
pub fn system_prefers_dark() -> bool {
    #[cfg(windows)]
    {
        let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        if let Ok(k) = hkcu.open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            && let Ok(v) = k.get_value::<u32, _>("AppsUseLightTheme")
        {
            return v == 0;
        }
    }
    #[cfg(target_os = "linux")]
    {
        // GNOME's setting; KDE, Cinnamon and others keep it up to date too.
        let out = std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "color-scheme"])
            .output();
        if let Ok(o) = out
            && o.status.success()
        {
            return !String::from_utf8_lossy(&o.stdout).contains("light");
        }
    }
    true
}

pub fn default_device_hint() -> &'static str {
    if cfg!(windows) {
        "Settings > System > Sound"
    } else if cfg!(target_os = "macos") {
        "System Settings > Sound"
    } else {
        "in your sound settings"
    }
}

/// Open the system's sound settings. False if there is nothing to open.
pub fn open_sound_settings() -> bool {
    use std::process::Command;
    let ok = if cfg!(windows) {
        Command::new("explorer.exe").arg("ms-settings:sound").spawn().is_ok()
    } else if cfg!(target_os = "macos") {
        Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.sound")
            .spawn()
            .is_ok()
    } else {
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        linux_mixers(&desktop).into_iter().any(|cmd| {
            Command::new(cmd[0]).args(&cmd[1..]).spawn().is_ok_and(|mut child| {
                // collect the exit status, or a closed mixer stays behind as a zombie
                std::thread::spawn(move || child.wait());
                true
            })
        })
    };
    if !ok {
        log::warn!("could not open the system sound settings");
    }
    ok
}

/// Sound settings programs, best first: the desktop's own, then stand-alone mixers.
fn linux_mixers(desktop: &str) -> Vec<&'static [&'static str]> {
    const OWN: [(&str, &[&str]); 6] = [
        ("GNOME", &["gnome-control-center", "sound"]),
        ("KDE", &["systemsettings", "kcm_pulseaudio"]),
        ("Cinnamon", &["cinnamon-settings", "sound"]),
        ("MATE", &["mate-volume-control"]),
        ("COSMIC", &["cosmic-settings", "sound"]),
        ("Hyprland", &["omarchy-shell", "shell", "toggle", "omarchy.audio"]),
    ];
    const ANY: [&[&str]; 3] = [&["pavucontrol"], &["pwvucontrol"], &["pavucontrol-qt"]];
    let own = OWN
        .iter()
        .filter(|(name, _)| {
            desktop
                .split(':')
                .any(|d| d.eq_ignore_ascii_case(name) || d == format!("X-{name}"))
        })
        .map(|(_, cmd)| *cmd);
    own.chain(ANY).collect()
}

/// Paint the native title bar and window border in the app's background colour, so the
/// frame blends into the window (Windows 11; no-op elsewhere). Returns false while the
/// OS window does not exist yet (winit creates it after the event loop starts): call
/// again later.
pub fn style_title_bar(window: &slint::Window, dark: bool, bg: slint::Color, text: slint::Color) -> bool {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Dwm::{DWMWINDOWATTRIBUTE, DwmSetWindowAttribute};
        use windows::core::BOOL;
        let handle = window.window_handle();
        let Ok(h) = handle.window_handle() else { return false };
        let RawWindowHandle::Win32(w) = h.as_raw() else {
            return false;
        };
        let hwnd = HWND(w.hwnd.get() as *mut core::ffi::c_void);
        let colorref = |c: slint::Color| (c.red() as u32) | ((c.green() as u32) << 8) | ((c.blue() as u32) << 16);
        let dark_flag = BOOL::from(dark);
        let (caption, border, text) = (colorref(bg), colorref(bg), colorref(text));
        const DARK_MODE: i32 = 20;
        const BORDER_COLOR: i32 = 34;
        const CAPTION_COLOR: i32 = 35;
        const TEXT_COLOR: i32 = 36;
        unsafe {
            let set = |attr: i32, v: *const core::ffi::c_void, n: u32| {
                DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(attr), v, n).is_ok()
            };
            let ok = set(DARK_MODE, &dark_flag as *const _ as _, 4);
            set(CAPTION_COLOR, &caption as *const _ as _, 4);
            set(BORDER_COLOR, &border as *const _ as _, 4);
            set(TEXT_COLOR, &text as *const _ as _, 4);
            ok
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (window, dark, bg, text);
        true
    }
}

/// Tell a Linux desktop which launcher entry (`unison-audio.desktop`) the window belongs
/// to, so it shows the right icon and name. Call before the window is shown.
pub fn set_app_id() {
    #[cfg(target_os = "linux")]
    if let Err(e) = slint::set_xdg_app_id("unison-audio") {
        log::warn!("could not set the app id: {e}");
    }
}

/// The release build is a GUI program (no console window). When started from a
/// terminal with CLI options, print into that terminal.
pub fn attach_parent_console() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
