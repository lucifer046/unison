//! Remembers per-device choices (on/off, volume, delay), theme, running state and
//! window size between runs, as JSON in the per-user config folder.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedOutput {
    pub enabled: bool,
    /// Digital gain, only used for devices without an OS volume control.
    pub volume: f32,
    pub delay_ms: u32,
}

impl Default for SavedOutput {
    fn default() -> Self {
        Self {
            enabled: false,
            volume: 1.0,
            delay_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Geometry {
    pub width: u32,
    pub height: u32,
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Data {
    pub theme: Option<String>,
    /// The user pressed Pause (mirroring otherwise runs whenever a device is on).
    #[serde(default)]
    pub paused: bool,
    pub window: Option<Geometry>,
    /// Self-updating copies only (AppImage, .tar.gz). Not set = on.
    #[serde(default)]
    pub auto_update: Option<bool>,
    /// Unix time of the last look for a new version.
    #[serde(default)]
    pub update_checked: Option<u64>,
    #[serde(default)]
    pub outputs: HashMap<String, SavedOutput>,
}

pub struct Store {
    path: Option<PathBuf>,
    pub data: Data,
    dirty: bool,
}

impl Store {
    pub fn open(path: PathBuf) -> Self {
        let data = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self {
            path: Some(path),
            data,
            dirty: false,
        }
    }

    /// Not persisted (screenshots, tests).
    pub fn memory() -> Self {
        Self {
            path: None,
            data: Data::default(),
            dirty: false,
        }
    }

    pub fn output(&self, id: &str) -> SavedOutput {
        self.data.outputs.get(id).cloned().unwrap_or_default()
    }

    pub fn set_output(&mut self, id: &str, out: SavedOutput) {
        self.data.outputs.insert(id.to_string(), out);
        self.dirty = true;
    }

    pub fn touch(&mut self) {
        self.dirty = true;
    }

    pub fn save_if_dirty(&mut self) {
        if self.dirty {
            self.save();
        }
    }

    pub fn save(&mut self) {
        self.dirty = false;
        let Some(path) = &self.path else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match serde_json::to_string_pretty(&self.data) {
            Ok(s) => {
                if let Err(e) = write_atomic(path, s.as_bytes()) {
                    log::warn!("could not save settings to {}: {e}", path.display());
                }
            }
            Err(e) => log::warn!("could not encode settings: {e}"),
        }
    }
}

/// Write a temporary file next to `path`, then swap it in, so a crash at any moment
/// leaves either the old settings or the new ones, never half a file.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    let result = (|| {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?; // on disk before it replaces the old file
        drop(file);
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("unison-audio-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn filled(path: PathBuf) -> Store {
        let mut s = Store::open(path);
        for i in 0..200 {
            let out = SavedOutput {
                enabled: true,
                volume: 0.5,
                delay_ms: i,
            };
            s.set_output(&format!("device-{i}"), out);
        }
        s
    }

    #[test]
    fn settings_round_trip_and_leave_no_temporary_file() {
        let dir = temp_dir("round-trip");
        let path = dir.join("settings.json");
        let mut s = filled(path.clone());
        s.save();
        s.save(); // replacing an existing file works too
        assert_eq!(Store::open(path).output("device-120").delay_ms, 120);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Whatever moment the app dies at, the file on disk must be complete.
    #[test]
    fn settings_file_is_never_half_written() {
        let dir = temp_dir("atomic");
        let path = dir.join("settings.json");
        let mut s = filled(path.clone());
        s.save();
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let reader = scope.spawn(|| {
                let mut broken = 0;
                while !done.load(Ordering::Relaxed) {
                    if let Ok(text) = std::fs::read_to_string(&path)
                        && serde_json::from_str::<Data>(&text).is_err()
                    {
                        broken += 1;
                    }
                }
                broken
            });
            for _ in 0..200 {
                s.save();
            }
            done.store(true, Ordering::Relaxed);
            assert_eq!(reader.join().unwrap(), 0, "a reader saw an incomplete settings file");
        });
        std::fs::remove_dir_all(dir).unwrap();
    }
}
