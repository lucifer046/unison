//! Remembers per-device choices (on/off, volume, delay), theme, running state and
//! window size between runs, as JSON in the per-user config folder.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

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
                if let Err(e) = std::fs::write(path, s) {
                    log::warn!("could not save settings to {}: {e}", path.display());
                }
            }
            Err(e) => log::warn!("could not encode settings: {e}"),
        }
    }
}
