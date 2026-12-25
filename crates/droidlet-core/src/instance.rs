//! Multi-instance manager storing lightweight metadata and sparse overlay disks.

use crate::config::{validate_instance_name, InstanceConfig, Preset};
use crate::image::{create_sparse_disk, inspect_image, ImageInfo};
use crate::{data_dir, Error, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Filesystem handle to a created droidlet instance.
#[derive(Debug, Clone)]
pub struct Instance {
    pub dir: PathBuf,
    pub config: InstanceConfig,
    pub userdata_disk: PathBuf,
    pub disk_info: Option<ImageInfo>,
}

/// Returns the root folder holding all instances.
pub fn instances_root() -> PathBuf {
    data_dir().join("instances")
}

/// Returns the directory for a named instance.
pub fn instance_dir(name: &str) -> Result<PathBuf> {
    validate_instance_name(name)?;
    Ok(instances_root().join(name))
}

/// Creates a new lightweight instance with a sparse userdata overlay disk.
pub fn create_instance(
    name: &str,
    preset: Preset,
    overrides: impl FnOnce(&mut InstanceConfig),
) -> Result<Instance> {
    let dir = instance_dir(name)?;
    if dir.exists() {
        return Err(Error::AlreadyExists(format!(
            "instance '{name}' already exists at {}",
            dir.display()
        )));
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let mut config = InstanceConfig::from_preset(name, preset, now);
    overrides(&mut config);
    config.validate()?;

    fs::create_dir_all(&dir)?;
    let userdata_disk = dir.join("userdata.img");
    let disk_info = match create_sparse_disk(&userdata_disk, config.disk_mb) {
        Ok(info) => info,
        Err(e) => {
            let _ = fs::remove_dir_all(&dir);
            return Err(e);
        }
    };

    let config_path = dir.join("instance.toml");
    if let Err(e) = fs::write(&config_path, config.to_toml()) {
        let _ = fs::remove_dir_all(&dir);
        return Err(e.into());
    }

    Ok(Instance {
        dir,
        config,
        userdata_disk,
        disk_info: Some(disk_info),
    })
}

/// Loads a single instance by name.
pub fn load_instance(name: &str) -> Result<Instance> {
    let dir = instance_dir(name)?;
    if !dir.exists() {
        return Err(Error::NotFound(format!("instance '{name}' does not exist")));
    }
    load_instance_from_dir(&dir)
}

/// Lists all valid instances sorted alphabetically by name.
pub fn list_instances() -> Result<Vec<Instance>> {
    let root = instances_root();
    if !root.exists() {
        return Ok(Vec::new());
    }

    let mut items = Vec::new();
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() && path.join("instance.toml").is_file() {
            if let Ok(inst) = load_instance_from_dir(&path) {
                items.push(inst);
            }
        }
    }
    items.sort_by(|a, b| a.config.name.cmp(&b.config.name));
    Ok(items)
}

/// Deletes an instance and its sparse overlay disk.
pub fn remove_instance(name: &str) -> Result<PathBuf> {
    let dir = instance_dir(name)?;
    if !dir.exists() {
        return Err(Error::NotFound(format!("instance '{name}' does not exist")));
    }
    fs::remove_dir_all(&dir)?;
    Ok(dir)
}

/// Snapshot metadata saved under `<instance>/snapshots/<tag>/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotInfo {
    pub tag: String,
    pub dir: PathBuf,
    pub created_unix_secs: u64,
    pub config_bytes: u64,
}

/// Clones an existing instance's configuration into a new lightweight instance
/// with its own fresh sparse userdata disk and unique ADB port.
pub fn clone_instance(src_name: &str, dst_name: &str) -> Result<Instance> {
    let src = load_instance(src_name)?;
    let port = next_available_adb_port();
    create_instance(dst_name, src.config.preset, |c| {
        c.ram_mb = src.config.ram_mb;
        c.disk_mb = src.config.disk_mb;
        c.cpus = src.config.cpus;
        c.width = src.config.width;
        c.height = src.config.height;
        c.dpi = src.config.dpi;
        c.gpu = src.config.gpu;
        c.android_api = src.config.android_api;
        c.adb_port = port;
        c.base_image = src.config.base_image.clone();
        c.headless = src.config.headless;
        c.enable_zram = src.config.enable_zram;
        c.boot_animation = src.config.boot_animation;
        c.camera_front = src.config.camera_front.clone();
        c.camera_back = src.config.camera_back.clone();
        c.audio = src.config.audio;
        c.quick_boot = src.config.quick_boot;
        c.network_speed = src.config.network_speed.clone();
    })
}

/// Updates a single validated key in an instance's `instance.toml`.
pub fn update_config_key(name: &str, key: &str, value: &str) -> Result<InstanceConfig> {
    let mut inst = load_instance(name)?;
    let c = &mut inst.config;
    match key {
        "ram_mb" => {
            c.ram_mb = value
                .parse()
                .map_err(|_| Error::InvalidInput("invalid ram_mb".into()))?
        }
        "disk_mb" => {
            c.disk_mb = value
                .parse()
                .map_err(|_| Error::InvalidInput("invalid disk_mb".into()))?
        }
        "cpus" => {
            c.cpus = value
                .parse()
                .map_err(|_| Error::InvalidInput("invalid cpus".into()))?
        }
        "width" => {
            c.width = value
                .parse()
                .map_err(|_| Error::InvalidInput("invalid width".into()))?
        }
        "height" => {
            c.height = value
                .parse()
                .map_err(|_| Error::InvalidInput("invalid height".into()))?
        }
        "dpi" => {
            c.dpi = value
                .parse()
                .map_err(|_| Error::InvalidInput("invalid dpi".into()))?
        }
        "adb_port" => {
            c.adb_port = value
                .parse()
                .map_err(|_| Error::InvalidInput("invalid adb_port".into()))?
        }
        "gpu" => c.gpu = value.parse()?,
        "preset" => c.preset = value.parse()?,
        "headless" => c.headless = parse_bool_str(key, value)?,
        "enable_zram" => c.enable_zram = parse_bool_str(key, value)?,
        "boot_animation" => c.boot_animation = parse_bool_str(key, value)?,
        "audio" => c.audio = parse_bool_str(key, value)?,
        "quick_boot" => c.quick_boot = parse_bool_str(key, value)?,
        "camera_front" => {
            c.camera_front = crate::media::validate_camera_mode(value)
                .map_err(Error::InvalidInput)?;
        }
        "camera_back" => {
            c.camera_back = crate::media::validate_camera_mode(value)
                .map_err(Error::InvalidInput)?;
        }
        "network_speed" => match value {
            "full" | "lte" | "umts" | "hsdpa" | "gsm" | "edge" => {
                c.network_speed = value.to_string()
            }
            other => {
                return Err(Error::InvalidInput(format!(
                    "invalid network_speed '{other}' (expected: full, lte, umts, hsdpa, gsm, edge)"
                )))
            }
        },
        "base_image" => {
            c.base_image = if value.is_empty() {
                None
            } else {
                Some(PathBuf::from(value))
            };
        }
        other => {
            return Err(Error::InvalidInput(format!(
                "unknown or immutable config key '{other}'"
            )));
        }
    }
    c.validate()?;
    fs::write(inst.dir.join("instance.toml"), c.to_toml())?;
    Ok(inst.config)
}

fn parse_bool_str(key: &str, value: &str) -> Result<bool> {
    match value {
        "true" | "1" | "yes" => Ok(true),
        "false" | "0" | "no" => Ok(false),
        _ => Err(Error::InvalidInput(format!(
            "invalid boolean for '{key}': {value} (expected true/false)"
        ))),
    }
}

/// Saves a lightweight configuration & metadata snapshot for `name`.
pub fn save_snapshot(name: &str, tag: &str) -> Result<SnapshotInfo> {
    validate_instance_name(tag)?;
    let inst = load_instance(name)?;
    let snap_dir = inst.dir.join("snapshots").join(tag);
    if snap_dir.exists() {
        return Err(Error::AlreadyExists(format!(
            "snapshot '{tag}' already exists for instance '{name}'"
        )));
    }
    fs::create_dir_all(&snap_dir)?;
    let toml = inst.config.to_toml();
    let cfg_path = snap_dir.join("instance.toml");
    fs::write(&cfg_path, &toml)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    fs::write(snap_dir.join("meta.txt"), format!("{now}\n"))?;
    Ok(SnapshotInfo {
        tag: tag.to_string(),
        dir: snap_dir,
        created_unix_secs: now,
        config_bytes: toml.len() as u64,
    })
}

/// Lists snapshots saved for an instance sorted by tag name.
pub fn list_snapshots(name: &str) -> Result<Vec<SnapshotInfo>> {
    let inst = load_instance(name)?;
    let root = inst.dir.join("snapshots");
    if !root.exists() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() && path.join("instance.toml").is_file() {
            let tag = entry.file_name().to_string_lossy().to_string();
            let config_bytes = fs::metadata(path.join("instance.toml"))
                .map(|m| m.len())
                .unwrap_or(0);
            let created_unix_secs = fs::read_to_string(path.join("meta.txt"))
                .ok()
                .and_then(|s| s.trim().parse::<u64>().ok())
                .unwrap_or(0);
            items.push(SnapshotInfo {
                tag,
                dir: path,
                created_unix_secs,
                config_bytes,
            });
        }
    }
    items.sort_by(|a, b| a.tag.cmp(&b.tag));
    Ok(items)
}

/// Restores an instance's `instance.toml` from a saved snapshot.
pub fn restore_snapshot(name: &str, tag: &str) -> Result<InstanceConfig> {
    validate_instance_name(tag)?;
    let inst = load_instance(name)?;
    let snap_cfg = inst.dir.join("snapshots").join(tag).join("instance.toml");
    if !snap_cfg.is_file() {
        return Err(Error::NotFound(format!(
            "snapshot '{tag}' not found for instance '{name}'"
        )));
    }
    let raw = fs::read_to_string(&snap_cfg)?;
    let cfg = InstanceConfig::from_toml(&raw)?;
    fs::write(inst.dir.join("instance.toml"), cfg.to_toml())?;
    Ok(cfg)
}

/// Assigns the next unused even/odd adb port starting from `5555`.
pub fn next_available_adb_port() -> u16 {
    let used: Vec<u16> = list_instances()
        .unwrap_or_default()
        .into_iter()
        .map(|i| i.config.adb_port)
        .collect();
    let mut port = 5555u16;
    while used.contains(&port) && port < 5855 {
        port += 2;
    }
    port
}

fn load_instance_from_dir(dir: &Path) -> Result<Instance> {
    let config_path = dir.join("instance.toml");
    let raw = fs::read_to_string(&config_path)?;
    let config = InstanceConfig::from_toml(&raw)?;
    let userdata_disk = dir.join("userdata.img");
    let disk_info = if userdata_disk.is_file() {
        inspect_image(&userdata_disk).ok()
    } else {
        None
    };
    Ok(Instance {
        dir: dir.to_path_buf(),
        config,
        userdata_disk,
        disk_info,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    #[test]
    fn instance_lifecycle_works() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let tmp_home = env::temp_dir().join(format!("droidlet_inst_test_{nanos}"));
        env::set_var("DROIDLET_HOME", &tmp_home);

        let created = create_instance("test-dev", Preset::UltraLight, |c| {
            c.ram_mb = 512;
            c.disk_mb = 256;
        })
        .expect("create failed");
        assert_eq!(created.config.name, "test-dev");
        assert!(created.userdata_disk.is_file());

        let loaded = load_instance("test-dev").expect("load failed");
        assert_eq!(loaded.config.ram_mb, 512);

        let list = list_instances().expect("list failed");
        assert_eq!(list.len(), 1);

        let updated = update_config_key("test-dev", "ram_mb", "768").expect("config update failed");
        assert_eq!(updated.ram_mb, 768);

        let snap = save_snapshot("test-dev", "clean").expect("snapshot save failed");
        assert_eq!(snap.tag, "clean");
        assert_eq!(list_snapshots("test-dev").unwrap().len(), 1);

        update_config_key("test-dev", "ram_mb", "1024").unwrap();
        let restored = restore_snapshot("test-dev", "clean").expect("snapshot restore failed");
        assert_eq!(restored.ram_mb, 768);

        let cloned = clone_instance("test-dev", "test-clone").expect("clone failed");
        assert_eq!(cloned.config.ram_mb, 768);
        assert_ne!(cloned.config.adb_port, restored.adb_port);
        remove_instance("test-clone").expect("remove clone failed");

        remove_instance("test-dev").expect("remove failed");
        assert!(list_instances().unwrap().is_empty());

        let _ = fs::remove_dir_all(&tmp_home);
        env::remove_var("DROIDLET_HOME");
    }
}
