//! Instance configuration and resource presets with zero-dependency TOML-lite serialization.

use crate::{Error, Result};
use std::path::PathBuf;
use std::str::FromStr;

/// Resource tuning presets tuned for low-RAM / low-disk hosts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// Minimum RAM/disk footprint for headless tests or 4 GB hosts.
    UltraLight,
    /// Sweet spot for light Android apps, ADB debugging, and hot reload.
    Dev,
    /// Higher resolution & memory headroom for heavier apps.
    Balanced,
}

impl Preset {
    pub fn as_str(self) -> &'static str {
        match self {
            Preset::UltraLight => "ultra-light",
            Preset::Dev => "dev",
            Preset::Balanced => "balanced",
        }
    }

    pub fn defaults(self) -> (u32, u32, u32, u32, u32, u32) {
        // (ram_mb, disk_mb, cpus, width, height, dpi)
        match self {
            Preset::UltraLight => (512, 1024, 1, 540, 960, 240),
            Preset::Dev => (1024, 2048, 2, 720, 1280, 320),
            Preset::Balanced => (2048, 4096, 4, 1080, 1920, 420),
        }
    }
}

impl FromStr for Preset {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "ultra-light" | "ultralight" | "lite" | "tiny" => Ok(Preset::UltraLight),
            "dev" | "light" => Ok(Preset::Dev),
            "balanced" | "standard" => Ok(Preset::Balanced),
            other => Err(Error::InvalidInput(format!(
                "unknown preset '{other}' (expected: ultra-light, dev, balanced)"
            ))),
        }
    }
}

/// GPU presentation backend preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuMode {
    Auto,
    Host,
    Software,
    Off,
}

impl GpuMode {
    pub fn as_str(self) -> &'static str {
        match self {
            GpuMode::Auto => "auto",
            GpuMode::Host => "host",
            GpuMode::Software => "software",
            GpuMode::Off => "off",
        }
    }
}

impl FromStr for GpuMode {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(GpuMode::Auto),
            "host" | "gpu" | "hardware" => Ok(GpuMode::Host),
            "software" | "swiftshader" | "sw" => Ok(GpuMode::Software),
            "off" | "headless" | "none" => Ok(GpuMode::Off),
            other => Err(Error::InvalidInput(format!(
                "unknown gpu mode '{other}' (expected: auto, host, software, off)"
            ))),
        }
    }
}

/// Persistent configuration for a single droidlet instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceConfig {
    pub name: String,
    pub preset: Preset,
    pub ram_mb: u32,
    pub disk_mb: u32,
    pub cpus: u32,
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
    pub gpu: GpuMode,
    pub android_api: u32,
    pub adb_port: u16,
    pub base_image: Option<PathBuf>,
    pub headless: bool,
    pub enable_zram: bool,
    pub boot_animation: bool,
    pub camera_front: String,
    pub camera_back: String,
    pub audio: bool,
    pub quick_boot: bool,
    pub network_speed: String,
    pub created_unix_secs: u64,
}

impl InstanceConfig {
    /// Creates a validated configuration from a preset.
    pub fn from_preset(name: impl Into<String>, preset: Preset, created_unix_secs: u64) -> Self {
        let (ram_mb, disk_mb, cpus, width, height, dpi) = preset.defaults();
        Self {
            name: name.into(),
            preset,
            ram_mb,
            disk_mb,
            cpus,
            width,
            height,
            dpi,
            gpu: GpuMode::Auto,
            android_api: 34,
            adb_port: 5555,
            base_image: None,
            headless: false,
            enable_zram: true,
            boot_animation: true,
            camera_front: "emulated".to_string(),
            camera_back: "webcam0".to_string(),
            audio: true,
            quick_boot: true,
            network_speed: "full".to_string(),
            created_unix_secs,
        }
    }

    /// Validates resource limits and identifier rules.
    pub fn validate(&self) -> Result<()> {
        validate_instance_name(&self.name)?;
        if self.ram_mb < 256 || self.ram_mb > 65536 {
            return Err(Error::Config(format!(
                "ram_mb must be between 256 and 65536 (got {})",
                self.ram_mb
            )));
        }
        if self.disk_mb < 256 || self.disk_mb > 1_048_576 {
            return Err(Error::Config(format!(
                "disk_mb must be between 256 and 1048576 (got {})",
                self.disk_mb
            )));
        }
        if self.cpus == 0 || self.cpus > 64 {
            return Err(Error::Config(format!(
                "cpus must be between 1 and 64 (got {})",
                self.cpus
            )));
        }
        if self.width < 240 || self.height < 240 {
            return Err(Error::Config(format!(
                "resolution {}x{} is too small (min 240x240)",
                self.width, self.height
            )));
        }
        if self.dpi < 80 || self.dpi > 960 {
            return Err(Error::Config(format!(
                "dpi must be between 80 and 960 (got {})",
                self.dpi
            )));
        }
        if self.adb_port < 1024 {
            return Err(Error::Config(format!(
                "adb_port must be >= 1024 (got {})",
                self.adb_port
            )));
        }
        Ok(())
    }

    /// Serializes this configuration into a clean, human-editable `instance.toml`.
    pub fn to_toml(&self) -> String {
        let base_image = match &self.base_image {
            Some(p) => format!("\"{}\"", p.to_string_lossy().replace('\\', "/")),
            None => "\"\"".to_string(),
        };
        format!(
            "# droidlet instance configuration\n\
             name = \"{}\"\n\
             preset = \"{}\"\n\
             ram_mb = {}\n\
             disk_mb = {}\n\
             cpus = {}\n\
             width = {}\n\
             height = {}\n\
             dpi = {}\n\
             gpu = \"{}\"\n\
             android_api = {}\n\
             adb_port = {}\n\
             base_image = {}\n\
             headless = {}\n\
             enable_zram = {}\n\
             boot_animation = {}\n\
             camera_front = \"{}\"\n\
             camera_back = \"{}\"\n\
             audio = {}\n\
             quick_boot = {}\n\
             network_speed = \"{}\"\n\
             created_unix_secs = {}\n",
            self.name,
            self.preset.as_str(),
            self.ram_mb,
            self.disk_mb,
            self.cpus,
            self.width,
            self.height,
            self.dpi,
            self.gpu.as_str(),
            self.android_api,
            self.adb_port,
            base_image,
            self.headless,
            self.enable_zram,
            self.boot_animation,
            self.camera_front,
            self.camera_back,
            self.audio,
            self.quick_boot,
            self.network_speed,
            self.created_unix_secs,
        )
    }

    /// Parses an `instance.toml` produced by [`Self::to_toml`].
    pub fn from_toml(content: &str) -> Result<Self> {
        let mut cfg = Self::from_preset("default", Preset::UltraLight, 0);
        for (line_no, raw) in content.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, val) = line.split_once('=').ok_or_else(|| {
                Error::Config(format!("line {}: expected 'key = value'", line_no + 1))
            })?;
            let key = key.trim();
            let val = val.trim().trim_matches('"');
            match key {
                "name" => cfg.name = val.to_string(),
                "preset" => cfg.preset = Preset::from_str(val)?,
                "ram_mb" => cfg.ram_mb = parse_num(key, val, line_no)?,
                "disk_mb" => cfg.disk_mb = parse_num(key, val, line_no)?,
                "cpus" => cfg.cpus = parse_num(key, val, line_no)?,
                "width" => cfg.width = parse_num(key, val, line_no)?,
                "height" => cfg.height = parse_num(key, val, line_no)?,
                "dpi" => cfg.dpi = parse_num(key, val, line_no)?,
                "gpu" => cfg.gpu = GpuMode::from_str(val)?,
                "android_api" => cfg.android_api = parse_num(key, val, line_no)?,
                "adb_port" => cfg.adb_port = parse_num(key, val, line_no)?,
                "base_image" => {
                    cfg.base_image = if val.is_empty() {
                        None
                    } else {
                        Some(PathBuf::from(val))
                    };
                }
                "headless" => cfg.headless = parse_bool(key, val, line_no)?,
                "enable_zram" => cfg.enable_zram = parse_bool(key, val, line_no)?,
                "boot_animation" => cfg.boot_animation = parse_bool(key, val, line_no)?,
                "camera_front" => cfg.camera_front = val.to_string(),
                "camera_back" => cfg.camera_back = val.to_string(),
                "audio" => cfg.audio = parse_bool(key, val, line_no)?,
                "quick_boot" => cfg.quick_boot = parse_bool(key, val, line_no)?,
                "network_speed" => cfg.network_speed = val.to_string(),
                "created_unix_secs" => cfg.created_unix_secs = parse_num(key, val, line_no)?,
                _ => {
                    // Forward-compatible: ignore unknown future keys.
                }
            }
        }
        cfg.validate()?;
        Ok(cfg)
    }
}

fn parse_num<T: FromStr>(key: &str, val: &str, line_no: usize) -> Result<T> {
    val.parse::<T>()
        .map_err(|_| Error::Config(format!("line {}: invalid number for '{key}': {val}", line_no + 1)))
}

fn parse_bool(key: &str, val: &str, line_no: usize) -> Result<bool> {
    match val {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(Error::Config(format!(
            "line {}: invalid boolean for '{key}': {val}",
            line_no + 1
        ))),
    }
}

/// Validates an instance name (safe across Windows/Linux filesystems and prevents path traversal).
pub fn validate_instance_name(name: &str) -> Result<()> {
    if name.is_empty() {
        return Err(Error::InvalidInput("instance name cannot be empty".into()));
    }
    if name.len() > 48 {
        return Err(Error::InvalidInput(
            "instance name must be 48 characters or fewer".into(),
        ));
    }
    let valid_chars = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !valid_chars || name.starts_with('-') || name.starts_with('_') {
        return Err(Error::InvalidInput(format!(
            "invalid instance name '{name}': use ASCII letters, digits, '-' or '_' (must start with letter/digit)"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toml_roundtrip() {
        let mut cfg = InstanceConfig::from_preset("dev-api34", Preset::Dev, 1_700_000_000);
        cfg.base_image = Some(PathBuf::from("C:/images/system.img"));
        cfg.headless = true;
        let encoded = cfg.to_toml();
        let decoded = InstanceConfig::from_toml(&encoded).expect("roundtrip parse failed");
        assert_eq!(decoded, cfg);
    }

    #[test]
    fn rejects_traversal_names() {
        assert!(validate_instance_name("../bad").is_err());
        assert!(validate_instance_name("foo/bar").is_err());
        assert!(validate_instance_name("-flag").is_err());
        assert!(validate_instance_name("dev_1-test").is_ok());
    }
}
