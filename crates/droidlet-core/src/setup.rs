//! Automated lean Android emulator & AVD provisioning (`droidlet setup`).
//!
//! Creates a clean, low-RAM, webcam-enabled AOSP AVD pointer (`.ini` + `config.ini`)
//! and optionally runs `sdkmanager` using JDK 17+ discovered on the host.

use crate::adb;
use crate::{Error, Result};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

/// Options controlling lean Android emulator + AVD setup.
#[derive(Debug, Clone)]
pub struct SetupOptions {
    pub sdk_dir: PathBuf,
    pub api: u32,
    pub avd_name: String,
    pub ram_mb: u32,
    pub gpu_mode: String,
    pub camera_back: String,
    pub dry_run: bool,
}

/// Writes the official Android AVD `.ini` and tuned low-RAM `config.ini`.
pub fn write_avd_files(opts: &SetupOptions) -> Result<PathBuf> {
    let avd_home = opts.sdk_dir.join("avd");
    let avd_dir = avd_home.join(format!("{}.avd", opts.avd_name));
    let sys_rel = format!("system-images\\android-{}\\default\\x86_64\\", opts.api);
    let sys_rel_os = if cfg!(windows) {
        sys_rel
    } else {
        format!("system-images/android-{}/default/x86_64/", opts.api)
    };

    fs::create_dir_all(&avd_dir)?;

    let ini_content = format!(
        "avd.ini.encoding=UTF-8\npath={}\npath.rel=avd{}{}.avd\ntarget=android-{}\n",
        avd_dir.display(),
        std::path::MAIN_SEPARATOR,
        opts.avd_name,
        opts.api
    );
    let ini_path = avd_home.join(format!("{}.ini", opts.avd_name));
    fs::write(&ini_path, ini_content)?;

    let cfg_content = format!(
        "AvdId={name}\n\
         PlayStore.enabled=false\n\
         abi.type=x86_64\n\
         avd.ini.displayname={name} (AOSP {api} Lean)\n\
         avd.ini.encoding=UTF-8\n\
         disk.dataPartition.size=1536M\n\
         fastboot.forceColdBoot=no\n\
         fastboot.forceFastBoot=yes\n\
         hw.accelerometer=yes\n\
         hw.arc=false\n\
         hw.audioInput=yes\n\
         hw.audioOutput=yes\n\
         hw.battery=yes\n\
         hw.camera.back={cam}\n\
         hw.camera.front=emulated\n\
         hw.cpu.arch=x86_64\n\
         hw.cpu.ncore=2\n\
         hw.dPad=no\n\
         hw.gps=yes\n\
         hw.gpu.enabled=yes\n\
         hw.gpu.mode={gpu}\n\
         hw.initialOrientation=Portrait\n\
         hw.keyboard=yes\n\
         hw.lcd.density=240\n\
         hw.lcd.height=960\n\
         hw.lcd.width=540\n\
         hw.mainKeys=no\n\
         hw.ramSize={ram}\n\
         hw.sdCard=no\n\
         hw.sensors.orientation=yes\n\
         hw.sensors.proximity=yes\n\
         hw.trackBall=no\n\
         image.sysdir.1={sys}\n\
         runtime.network.latency=none\n\
         runtime.network.speed=full\n\
         showDeviceFrame=no\n\
         tag.display=Default Android System Image\n\
         tag.id=default\n\
         vm.heapSize=128\n",
        name = opts.avd_name,
        api = opts.api,
        cam = opts.camera_back,
        gpu = opts.gpu_mode,
        ram = opts.ram_mb,
        sys = sys_rel_os,
    );
    fs::write(avd_dir.join("config.ini"), cfg_content)?;
    Ok(ini_path)
}

/// Attempts to locate a JDK 17+ home directory (required by modern `sdkmanager`).
pub fn find_jdk17_home() -> Option<PathBuf> {
    if let Some(jh) = env::var_os("JAVA_HOME") {
        let p = PathBuf::from(jh);
        if p.join("bin").exists() {
            return Some(p);
        }
    }
    #[cfg(windows)]
    {
        use std::path::Path;
        for base in [
            r"D:\java17",
            r"C:\Program Files\Eclipse Adoptium",
            r"C:\Program Files\Microsoft",
            r"C:\Program Files\Java",
        ] {
            let root = Path::new(base);
            if let Ok(rd) = fs::read_dir(root) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    let name = entry.file_name().to_string_lossy().to_string();
                    if p.is_dir() && (name.contains("17") || name.contains("21") || name.contains("22"))
                        && p.join("bin").join("javac.exe").is_file()
                    {
                        return Some(p);
                    }
                }
            }
        }
    }
    None
}

/// Runs `sdkmanager` (if not `dry_run`) to install emulator + lean AOSP image and creates the AVD.
pub fn run_setup(opts: &SetupOptions) -> Result<String> {
    let sdk = adb::discover_sdk();
    let img_pkg = format!("system-images;android-{};default;x86_64", opts.api);
    let plan = format!(
        "SDK dir  : {}\nImage    : {}\nAVD name : {} ({} MiB RAM, gpu={}, camera_back={})",
        opts.sdk_dir.display(),
        img_pkg,
        opts.avd_name,
        opts.ram_mb,
        opts.gpu_mode,
        opts.camera_back
    );
    if opts.dry_run {
        return Ok(format!("{plan}\nMode     : dry-run (no files modified)"));
    }

    let sdkman = sdk.sdkmanager.ok_or_else(|| {
        Error::NotFound(
            "sdkmanager not found (install Android command-line tools first)".into(),
        )
    })?;

    fs::create_dir_all(&opts.sdk_dir)?;
    let tmp = opts.sdk_dir.join("tmp");
    fs::create_dir_all(&tmp)?;

    let mut cmd = Command::new(&sdkman);
    cmd.arg(format!("--sdk_root={}", opts.sdk_dir.display()))
        .arg("emulator")
        .arg(&img_pkg)
        .env("ANDROID_SDK_ROOT", &opts.sdk_dir)
        .env("ANDROID_HOME", &opts.sdk_dir)
        .env("TEMP", &tmp)
        .env("TMP", &tmp)
        .env("JAVA_TOOL_OPTIONS", format!("-Djava.io.tmpdir={}", tmp.display()));

    if let Some(jdk) = find_jdk17_home() {
        let bin = jdk.join("bin");
        let path_sep = if cfg!(windows) { ";" } else { ":" };
        let new_path = format!(
            "{}{path_sep}{}",
            bin.display(),
            env::var("PATH").unwrap_or_default()
        );
        cmd.env("JAVA_HOME", &jdk).env("PATH", new_path);
    }

    let status = cmd.status()?;
    if !status.success() {
        return Err(Error::InvalidInput(format!(
            "sdkmanager exited with {status} (ensure JDK 17+ is installed and licenses are accepted)"
        )));
    }

    let ini = write_avd_files(opts)?;
    Ok(format!("{plan}\nCreated  : {}", ini.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn writes_valid_lean_avd_files() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!("droidlet_setup_test_{nanos}"));
        let opts = SetupOptions {
            sdk_dir: dir.clone(),
            api: 34,
            avd_name: "test-lite".into(),
            ram_mb: 1024,
            gpu_mode: "swiftshader_indirect".into(),
            camera_back: "webcam0".into(),
            dry_run: false,
        };
        let ini = write_avd_files(&opts).unwrap();
        assert!(ini.is_file());
        let cfg = fs::read_to_string(dir.join("avd/test-lite.avd/config.ini")).unwrap();
        assert!(cfg.contains("PlayStore.enabled=false"));
        assert!(cfg.contains("hw.camera.back=webcam0"));
        assert!(cfg.contains("hw.gpu.mode=swiftshader_indirect"));
        assert!(cfg.contains("fastboot.forceFastBoot=yes"));
        let _ = fs::remove_dir_all(&dir);
    }
}
