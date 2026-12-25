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

        remove_instance("test-dev").expect("remove failed");
        assert!(list_instances().unwrap().is_empty());

        let _ = fs::remove_dir_all(&tmp_home);
        env::remove_var("DROIDLET_HOME");
    }
}
