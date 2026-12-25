//! Lightweight keymap profile model translating desktop keyboard/mouse input
//! into normalized virtual touch coordinates (0.0..=1.0).

use crate::{data_dir, json_escape, Error, Result};
use std::fs;
use std::path::PathBuf;

/// A single desktop key mapped to a virtual Android touch action.
#[derive(Debug, Clone, PartialEq)]
pub enum TouchAction {
    Tap { x: f32, y: f32 },
    Swipe {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        duration_ms: u32,
    },
    Dpad { center_x: f32, center_y: f32, radius: f32 },
    Back,
    Home,
}

/// Binding connecting a key name (e.g. `"Space"`, `"WASD"`, `"Escape"`) to an action.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyBinding {
    pub key: String,
    pub label: String,
    pub action: TouchAction,
}

/// Complete keymap profile that can be shared as a tiny JSON file.
#[derive(Debug, Clone, PartialEq)]
pub struct KeymapProfile {
    pub name: String,
    pub bindings: Vec<KeyBinding>,
}

impl KeymapProfile {
    /// Clean default profile suited for app testing & light navigation.
    pub fn default_dev() -> Self {
        Self {
            name: "dev-default".into(),
            bindings: vec![
                KeyBinding {
                    key: "Escape".into(),
                    label: "Android Back".into(),
                    action: TouchAction::Back,
                },
                KeyBinding {
                    key: "F1".into(),
                    label: "Android Home".into(),
                    action: TouchAction::Home,
                },
                KeyBinding {
                    key: "PageUp".into(),
                    label: "Scroll Up".into(),
                    action: TouchAction::Swipe {
                        x1: 0.5,
                        y1: 0.3,
                        x2: 0.5,
                        y2: 0.78,
                        duration_ms: 180,
                    },
                },
                KeyBinding {
                    key: "PageDown".into(),
                    label: "Scroll Down".into(),
                    action: TouchAction::Swipe {
                        x1: 0.5,
                        y1: 0.78,
                        x2: 0.5,
                        y2: 0.3,
                        duration_ms: 180,
                    },
                },
                KeyBinding {
                    key: "Enter".into(),
                    label: "Center Tap".into(),
                    action: TouchAction::Tap { x: 0.5, y: 0.5 },
                },
            ],
        }
    }

    /// Clean preset for mobile apps/games using virtual WASD movement.
    pub fn default_wasd() -> Self {
        Self {
            name: "wasd-lite".into(),
            bindings: vec![
                KeyBinding {
                    key: "WASD".into(),
                    label: "Virtual Joystick".into(),
                    action: TouchAction::Dpad {
                        center_x: 0.18,
                        center_y: 0.74,
                        radius: 0.11,
                    },
                },
                KeyBinding {
                    key: "Space".into(),
                    label: "Primary Action".into(),
                    action: TouchAction::Tap { x: 0.84, y: 0.76 },
                },
                KeyBinding {
                    key: "Escape".into(),
                    label: "Android Back".into(),
                    action: TouchAction::Back,
                },
            ],
        }
    }

    /// Serializes this profile into compact, pretty-printed JSON.
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        out.push_str("{\n");
        out.push_str(&format!("  \"name\": \"{}\",\n", json_escape(&self.name)));
        out.push_str("  \"bindings\": [\n");
        for (i, b) in self.bindings.iter().enumerate() {
            let action_json = match b.action {
                TouchAction::Tap { x, y } => {
                    format!("{{\"type\":\"tap\",\"x\":{x:.3},\"y\":{y:.3}}}")
                }
                TouchAction::Swipe {
                    x1,
                    y1,
                    x2,
                    y2,
                    duration_ms,
                } => format!(
                    "{{\"type\":\"swipe\",\"x1\":{x1:.3},\"y1\":{y1:.3},\"x2\":{x2:.3},\"y2\":{y2:.3},\"duration_ms\":{duration_ms}}}"
                ),
                TouchAction::Dpad {
                    center_x,
                    center_y,
                    radius,
                } => format!(
                    "{{\"type\":\"dpad\",\"center_x\":{center_x:.3},\"center_y\":{center_y:.3},\"radius\":{radius:.3}}}"
                ),
                TouchAction::Back => "{\"type\":\"back\"}".to_string(),
                TouchAction::Home => "{\"type\":\"home\"}".to_string(),
            };
            let comma = if i + 1 < self.bindings.len() { "," } else { "" };
            out.push_str(&format!(
                "    {{\"key\":\"{}\",\"label\":\"{}\",\"action\":{}}}{comma}\n",
                json_escape(&b.key),
                json_escape(&b.label),
                action_json
            ));
        }
        out.push_str("  ]\n}\n");
        out
    }

    /// Saves this profile under `<data_dir>/keymaps/<name>.json`.
    pub fn save(&self) -> Result<PathBuf> {
        if self.name.is_empty()
            || !self
                .name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(Error::InvalidInput(format!(
                "invalid keymap name '{}'",
                self.name
            )));
        }
        let dir = data_dir().join("keymaps");
        fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{}.json", self.name));
        fs::write(&path, self.to_json())?;
        Ok(path)
    }

    /// Translates a bound key name into `adb shell input ...` arguments for a display size.
    pub fn to_adb_input_args(&self, key_name: &str, width: u32, height: u32) -> Result<Vec<String>> {
        let binding = self
            .bindings
            .iter()
            .find(|b| b.key.eq_ignore_ascii_case(key_name))
            .ok_or_else(|| {
                Error::NotFound(format!(
                    "key '{key_name}' not found in keymap '{}'",
                    self.name
                ))
            })?;
        Ok(match binding.action {
            TouchAction::Tap { x, y } => vec![
                "input".into(),
                "tap".into(),
                ((x * width as f32).round() as u32).to_string(),
                ((y * height as f32).round() as u32).to_string(),
            ],
            TouchAction::Swipe {
                x1,
                y1,
                x2,
                y2,
                duration_ms,
            } => vec![
                "input".into(),
                "swipe".into(),
                ((x1 * width as f32).round() as u32).to_string(),
                ((y1 * height as f32).round() as u32).to_string(),
                ((x2 * width as f32).round() as u32).to_string(),
                ((y2 * height as f32).round() as u32).to_string(),
                duration_ms.to_string(),
            ],
            TouchAction::Dpad {
                center_x,
                center_y,
                ..
            } => vec![
                "input".into(),
                "tap".into(),
                ((center_x * width as f32).round() as u32).to_string(),
                ((center_y * height as f32).round() as u32).to_string(),
            ],
            TouchAction::Back => vec!["input".into(), "keyevent".into(), "4".into()],
            TouchAction::Home => vec!["input".into(), "keyevent".into(), "3".into()],
        })
    }
}

/// Lists saved keymap JSON filenames inside `<data_dir>/keymaps`.
pub fn list_saved_keymaps() -> Vec<String> {
    let dir = data_dir().join("keymaps");
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<String> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) == Some("json") {
                p.file_stem().and_then(|s| s.to_str()).map(str::to_string)
            } else {
                None
            }
        })
        .collect();
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keymap_json_contains_expected_bindings() {
        let p = KeymapProfile::default_wasd();
        let json = p.to_json();
        assert!(json.contains("\"name\": \"wasd-lite\""));
        assert!(json.contains("\"type\":\"dpad\""));
        assert!(json.contains("\"key\":\"Space\""));
    }

    #[test]
    fn translates_bindings_to_adb_input_args() {
        let dev = KeymapProfile::default_dev();
        assert_eq!(
            dev.to_adb_input_args("Escape", 720, 1280).unwrap(),
            vec!["input", "keyevent", "4"]
        );
        assert_eq!(
            dev.to_adb_input_args("Enter", 720, 1280).unwrap(),
            vec!["input", "tap", "360", "640"]
        );
    }
}
