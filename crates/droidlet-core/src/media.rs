//! Host webcam and audio/microphone discovery for Android passthrough.
//!
//! Uses OS-native tools with zero external crates:
//! - Windows: `Win32_PnPEntity` (Camera/Image) & `Win32_SoundDevice`
//! - Linux: `/sys/class/video4linux/*/name` & `/proc/asound/cards`
//! - macOS: `system_profiler SPCameraDataType` & `system_profiler SPAudioDataType`

use crate::json_escape;

/// Discovered host media device (camera or audio/microphone).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaDevice {
    /// Emulator slot id, e.g. `"webcam0"` or `"audio0"`.
    pub id: String,
    pub name: String,
    pub kind: &'static str,
    pub status: String,
}

/// Snapshot of host webcam and audio peripherals available for passthrough.
#[derive(Debug, Clone, Default)]
pub struct HostHardware {
    pub cameras: Vec<MediaDevice>,
    pub audio: Vec<MediaDevice>,
}

impl HostHardware {
    pub fn to_json(&self) -> String {
        let cams = self
            .cameras
            .iter()
            .map(device_json)
            .collect::<Vec<_>>()
            .join(",");
        let aud = self
            .audio
            .iter()
            .map(device_json)
            .collect::<Vec<_>>()
            .join(",");
        format!("{{\"cameras\":[{cams}],\"audio\":[{aud}]}}")
    }
}

fn device_json(d: &MediaDevice) -> String {
    format!(
        "{{\"id\":\"{}\",\"name\":\"{}\",\"kind\":\"{}\",\"status\":\"{}\"}}",
        json_escape(&d.id),
        json_escape(&d.name),
        json_escape(d.kind),
        json_escape(&d.status)
    )
}

/// Probes host PC webcams and audio/microphone devices.
pub fn discover_hardware() -> HostHardware {
    #[cfg(windows)]
    {
        windows_media::discover()
    }
    #[cfg(target_os = "linux")]
    {
        linux_media::discover()
    }
    #[cfg(target_os = "macos")]
    {
        macos_media::discover()
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        HostHardware::default()
    }
}

/// Parses newline-delimited `name|status` records into indexed [`MediaDevice`] entries.
pub fn parse_pipe_devices(raw: &str, prefix: &str, kind: &'static str) -> Vec<MediaDevice> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (name, status) = trimmed
            .split_once('|')
            .map(|(n, s)| (n.trim(), s.trim()))
            .unwrap_or((trimmed, "OK"));
        if name.is_empty() {
            continue;
        }
        let id = format!("{prefix}{}", out.len());
        out.push(MediaDevice {
            id,
            name: name.to_string(),
            kind,
            status: status.to_string(),
        });
    }
    out
}

/// Validates an Android emulator camera source mode.
pub fn validate_camera_mode(mode: &str) -> Result<String, String> {
    let m = mode.trim().to_ascii_lowercase();
    match m.as_str() {
        "none" | "emulated" | "virtualscene" => Ok(m),
        s if s.starts_with("webcam") && s.len() > 6 && s[6..].chars().all(|c| c.is_ascii_digit()) => {
            Ok(s.to_string())
        }
        other => Err(format!(
            "invalid camera mode '{other}' (expected: none, emulated, virtualscene, webcam0, webcam1, ...)"
        )),
    }
}

#[cfg(windows)]
mod windows_media {
    use super::{parse_pipe_devices, HostHardware};
    use std::process::Command;

    pub fn discover() -> HostHardware {
        let cam_ps = r#"Get-CimInstance Win32_PnPEntity -ErrorAction SilentlyContinue | Where-Object { $_.PNPClass -in @('Camera','Image') -or $_.Name -match 'camera|webcam' } | ForEach-Object { "$($_.Name)|$($_.Status)" }"#;
        let aud_ps = r#"Get-CimInstance Win32_SoundDevice -ErrorAction SilentlyContinue | ForEach-Object { "$($_.Name)|$($_.Status)" }"#;

        let cameras = run_ps(cam_ps)
            .map(|s| parse_pipe_devices(&s, "webcam", "camera"))
            .unwrap_or_default();
        let audio = run_ps(aud_ps)
            .map(|s| parse_pipe_devices(&s, "audio", "audio"))
            .unwrap_or_default();

        HostHardware { cameras, audio }
    }

    fn run_ps(script: &str) -> Option<String> {
        let out = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

#[cfg(target_os = "linux")]
mod linux_media {
    use super::{HostHardware, MediaDevice};
    use std::fs;
    use std::path::Path;

    pub fn discover() -> HostHardware {
        let mut cameras = Vec::new();
        let v4l = Path::new("/sys/class/video4linux");
        if let Ok(rd) = fs::read_dir(v4l) {
            let mut entries: Vec<_> = rd.flatten().collect();
            entries.sort_by_key(|e| e.file_name());
            for e in entries {
                let name = fs::read_to_string(e.path().join("name"))
                    .map(|s| s.trim().to_string())
                    .unwrap_or_else(|_| e.file_name().to_string_lossy().to_string());
                cameras.push(MediaDevice {
                    id: format!("webcam{}", cameras.len()),
                    name,
                    kind: "camera",
                    status: "OK".into(),
                });
            }
        }
        let mut audio = Vec::new();
        if let Ok(cards) = fs::read_to_string("/proc/asound/cards") {
            for line in cards.lines() {
                if let Some((_, rest)) = line.split_once("]: ") {
                    let label = rest.trim().to_string();
                    if !label.is_empty() {
                        audio.push(MediaDevice {
                            id: format!("audio{}", audio.len()),
                            name: label,
                            kind: "audio",
                            status: "OK".into(),
                        });
                    }
                }
            }
        }
        HostHardware { cameras, audio }
    }
}

#[cfg(target_os = "macos")]
mod macos_media {
    use super::{HostHardware, MediaDevice};
    use std::process::Command;

    pub fn discover() -> HostHardware {
        let mut cameras = Vec::new();
        if let Ok(out) = Command::new("system_profiler")
            .arg("SPCameraDataType")
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                let t = line.trim();
                if t.ends_with(':') && t != "Camera:" && !t.starts_with("Model ID") {
                    cameras.push(MediaDevice {
                        id: format!("webcam{}", cameras.len()),
                        name: t.trim_end_matches(':').to_string(),
                        kind: "camera",
                        status: "OK".into(),
                    });
                }
            }
        }
        let mut audio = Vec::new();
        if let Ok(out) = Command::new("system_profiler")
            .arg("SPAudioDataType")
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                let t = line.trim();
                if t.ends_with(':')
                    && t != "Audio:"
                    && t != "Devices:"
                    && !t.contains("Output")
                    && !t.contains("Input")
                {
                    audio.push(MediaDevice {
                        id: format!("audio{}", audio.len()),
                        name: t.trim_end_matches(':').to_string(),
                        kind: "audio",
                        status: "OK".into(),
                    });
                }
            }
        }
        HostHardware { cameras, audio }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pipe_devices_and_validates_camera_modes() {
        let cams = parse_pipe_devices("Lenovo EasyCamera|OK\n\nUSB Cam|OK\n", "webcam", "camera");
        assert_eq!(cams.len(), 2);
        assert_eq!(cams[0].id, "webcam0");
        assert_eq!(cams[0].name, "Lenovo EasyCamera");
        assert_eq!(cams[1].id, "webcam1");

        assert_eq!(validate_camera_mode("webcam0").unwrap(), "webcam0");
        assert_eq!(validate_camera_mode("emulated").unwrap(), "emulated");
        assert_eq!(validate_camera_mode("virtualscene").unwrap(), "virtualscene");
        assert!(validate_camera_mode("banana").is_err());
    }
}
