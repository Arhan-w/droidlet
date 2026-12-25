//! Android SDK discovery, `adb` commands, and ultra-lean emulator/QEMU launch planning.

use crate::config::{GpuMode, InstanceConfig};
use crate::{Error, Result};
use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Discovered Android SDK paths and related host tooling.
#[derive(Debug, Clone, Default)]
pub struct SdkInfo {
    pub sdk_root: Option<PathBuf>,
    pub adb: Option<PathBuf>,
    pub emulator: Option<PathBuf>,
    pub qemu: Option<PathBuf>,
    pub sdkmanager: Option<PathBuf>,
    pub avdmanager: Option<PathBuf>,
    pub platforms: Vec<String>,
    pub system_images: Vec<String>,
    pub avds: Vec<String>,
}

/// Connected Android device entry parsed from `adb devices -l`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdbDevice {
    pub serial: String,
    pub state: String,
    pub details: String,
}

/// Locates Android SDK, `adb`, `emulator`, and `qemu-system-x86_64`.
pub fn discover_sdk() -> SdkInfo {
    let sdk_root = find_sdk_root();
    let exe = if cfg!(windows) { ".exe" } else { "" };

    let adb = sdk_root
        .as_ref()
        .map(|r| r.join("platform-tools").join(format!("adb{exe}")))
        .filter(|p| p.is_file())
        .or_else(|| find_local_sdk_file(&format!("platform-tools/adb{exe}")))
        .or_else(|| find_in_path(&format!("adb{exe}")));

    let emulator = sdk_root
        .as_ref()
        .map(|r| r.join("emulator").join(format!("emulator{exe}")))
        .filter(|p| p.is_file())
        .or_else(|| find_local_sdk_file(&format!("emulator/emulator{exe}")))
        .or_else(|| find_in_path(&format!("emulator{exe}")));

    let qemu = find_in_path(&format!("qemu-system-x86_64{exe}"))
        .or_else(|| find_in_path(&format!("qemu-system-aarch64{exe}")));

    let bat = if cfg!(windows) { ".bat" } else { "" };
    let sdkmanager = sdk_root
        .as_ref()
        .map(|r| {
            r.join("cmdline-tools")
                .join("latest")
                .join("bin")
                .join(format!("sdkmanager{bat}"))
        })
        .filter(|p| p.is_file())
        .or_else(|| find_local_sdk_file(&format!("cmdline-tools/latest/bin/sdkmanager{bat}")));
    let avdmanager = sdk_root
        .as_ref()
        .map(|r| {
            r.join("cmdline-tools")
                .join("latest")
                .join("bin")
                .join(format!("avdmanager{bat}"))
        })
        .filter(|p| p.is_file())
        .or_else(|| find_local_sdk_file(&format!("cmdline-tools/latest/bin/avdmanager{bat}")));

    let platforms = sdk_root
        .as_ref()
        .map(|r| list_subdirs(&r.join("platforms")))
        .unwrap_or_default();

    let system_images = sdk_root
        .as_ref()
        .map(|r| list_subdirs(&r.join("system-images")))
        .unwrap_or_default();

    let avds = list_avds(sdk_root.as_deref());

    SdkInfo {
        sdk_root,
        adb,
        emulator,
        qemu,
        sdkmanager,
        avdmanager,
        platforms,
        system_images,
        avds,
    }
}

/// Discovers installed Android Virtual Devices (AVDs) across standard and custom locations.
pub fn list_avds(sdk_root: Option<&Path>) -> Vec<String> {
    let mut dirs = Vec::new();
    if let Some(custom) = env::var_os("ANDROID_AVD_HOME") {
        dirs.push(PathBuf::from(custom));
    }
    if let Some(root) = sdk_root {
        dirs.push(root.join("avd"));
    }
    if let Some(profile) = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME")) {
        dirs.push(PathBuf::from(profile).join(".android").join("avd"));
    }
    let mut found = Vec::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().and_then(|s| s.to_str()) == Some("ini") {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    if !found.contains(&stem.to_string()) {
                        found.push(stem.to_string());
                    }
                }
            }
        }
    }
    found.sort();
    found
}

/// Returns the preferred directory where AVD `.ini`/`.avd` folders live.
pub fn avd_home_dir(sdk_root: Option<&Path>) -> PathBuf {
    if let Some(custom) = env::var_os("ANDROID_AVD_HOME") {
        return PathBuf::from(custom);
    }
    if let Some(root) = sdk_root {
        let candidate = root.join("avd");
        if candidate.is_dir() {
            return candidate;
        }
    }
    if let Some(profile) = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME")) {
        return PathBuf::from(profile).join(".android").join("avd");
    }
    PathBuf::from(".android").join("avd")
}

/// Lists connected devices using `adb devices -l`.
pub fn list_devices(sdk: &SdkInfo) -> Result<Vec<AdbDevice>> {
    let adb = require_adb(sdk)?;
    let output = Command::new(adb).args(["devices", "-l"]).output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Error::Adb(format!("adb devices failed: {}", stderr.trim())));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_adb_devices(&stdout))
}

/// Parses `adb devices -l` output into structured entries.
pub fn parse_adb_devices(output: &str) -> Vec<AdbDevice> {
    let mut devices = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("List of devices")
            || trimmed.starts_with('*')
        {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(serial) = parts.next() else {
            continue;
        };
        let Some(state) = parts.next() else {
            continue;
        };
        let details = parts.collect::<Vec<_>>().join(" ");
        devices.push(AdbDevice {
            serial: serial.to_string(),
            state: state.to_string(),
            details,
        });
    }
    devices
}

/// Installs an APK on the target (or default) Android device.
pub fn install_apk(sdk: &SdkInfo, serial: Option<&str>, apk: &Path) -> Result<String> {
    if !apk.is_file() {
        return Err(Error::NotFound(format!("APK not found: {}", apk.display())));
    }
    let adb = require_adb(sdk)?;
    let mut cmd = Command::new(adb);
    if let Some(s) = serial {
        cmd.args(["-s", s]);
    }
    cmd.arg("install").arg("-r").arg(apk);
    let output = cmd.output()?;
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if !output.status.success() {
        return Err(Error::Adb(format!("apk install failed: {}", combined.trim())));
    }
    Ok(combined.trim().to_string())
}

/// Runs an `adb shell <args...>` command inheriting stdout/stderr.
pub fn run_shell(sdk: &SdkInfo, serial: Option<&str>, args: &[String]) -> Result<i32> {
    let adb = require_adb(sdk)?;
    let mut cmd = Command::new(adb);
    if let Some(s) = serial {
        cmd.args(["-s", s]);
    }
    cmd.arg("shell").args(args);
    let status = cmd
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()?;
    Ok(status.code().unwrap_or(1))
}

/// Streams `adb logcat` filtered optionally by tag/spec.
pub fn run_logcat(sdk: &SdkInfo, serial: Option<&str>, filter: &[String]) -> Result<i32> {
    let adb = require_adb(sdk)?;
    let mut cmd = Command::new(adb);
    if let Some(s) = serial {
        cmd.args(["-s", s]);
    }
    cmd.arg("logcat").args(filter);
    let status = cmd
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()?;
    Ok(status.code().unwrap_or(1))
}

/// Captures a live PNG screenshot into memory via `adb exec-out screencap -p`.
pub fn screencap_bytes(sdk: &SdkInfo, serial: Option<&str>) -> Result<Vec<u8>> {
    let adb = require_adb(sdk)?;
    let mut cmd = Command::new(adb);
    if let Some(s) = serial {
        cmd.args(["-s", s]);
    }
    cmd.args(["exec-out", "screencap", "-p"]);
    let out = cmd.output()?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&output_stderr_safe(&out.stderr));
        return Err(Error::Adb(format!("screencap failed: {}", stderr.trim())));
    }
    if out.stdout.len() < 8 || &out.stdout[0..8] != b"\x89PNG\r\n\x1a\n" {
        return Err(Error::Adb(
            "screencap did not return valid PNG data (check device state)".into(),
        ));
    }
    Ok(out.stdout)
}

fn output_stderr_safe(bytes: &[u8]) -> &[u8] {
    bytes
}

/// Captures a live PNG screenshot from a connected Android device via `adb exec-out screencap -p`.
pub fn screencap(sdk: &SdkInfo, serial: Option<&str>, output_path: &Path) -> Result<u64> {
    let png = screencap_bytes(sdk, serial)?;
    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(output_path, &png)?;
    Ok(png.len() as u64)
}

/// Returns the last `lines` logcat entries without blocking (`adb logcat -d -t <N>`).
pub fn logcat_tail(sdk: &SdkInfo, serial: Option<&str>, lines: usize) -> Result<String> {
    let adb = require_adb(sdk)?;
    let n = lines.clamp(1, 500).to_string();
    let mut cmd = Command::new(adb);
    if let Some(s) = serial {
        cmd.args(["-s", s]);
    }
    cmd.args(["logcat", "-d", "-t", &n]);
    let out = cmd.output()?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(Error::Adb(format!("logcat failed: {}", stderr.trim())));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Stops a running Android emulator cleanly via `adb -s emulator-<console_port> emu kill`.
pub fn stop_emulator(sdk: &SdkInfo, console_port: u16) -> Result<String> {
    let serial = format!("emulator-{console_port}");
    emu_control(sdk, Some(&serial), &["kill"])
}

/// Forwards a host TCP port to a device TCP port via `adb forward`.
pub fn forward_port(
    sdk: &SdkInfo,
    serial: Option<&str>,
    local_port: u16,
    remote_port: u16,
) -> Result<()> {
    let adb = require_adb(sdk)?;
    let mut cmd = Command::new(adb);
    if let Some(s) = serial {
        cmd.args(["-s", s]);
    }
    cmd.args([
        "forward",
        &format!("tcp:{local_port}"),
        &format!("tcp:{remote_port}"),
    ]);
    let out = cmd.output()?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(Error::Adb(format!("adb forward failed: {}", stderr.trim())));
    }
    Ok(())
}

/// Executes an `adb shell input ...` command built from a keymap binding.
pub fn send_input_args(sdk: &SdkInfo, serial: Option<&str>, input_args: &[String]) -> Result<()> {
    let adb = require_adb(sdk)?;
    let mut cmd = Command::new(adb);
    if let Some(s) = serial {
        cmd.args(["-s", s]);
    }
    cmd.arg("shell").args(input_args);
    let out = cmd.output()?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(Error::Adb(format!("adb input failed: {}", stderr.trim())));
    }
    Ok(())
}

/// Builds low-RAM, fast-boot command-line arguments for Android SDK `emulator`
/// including real PC webcam passthrough (`-camera-back` / `-camera-front`),
/// audio/microphone toggle, and network throttling.
pub fn build_emulator_args(cfg: &InstanceConfig, avd_name: &str) -> Vec<String> {
    // Android Emulator requires an even console port (adb automatically uses console_port + 1).
    let console_port = if cfg.adb_port % 2 == 1 {
        cfg.adb_port.saturating_sub(1)
    } else {
        cfg.adb_port
    };
    let mut args = vec![
        "-avd".to_string(),
        avd_name.to_string(),
        "-memory".to_string(),
        cfg.ram_mb.to_string(),
        "-cores".to_string(),
        cfg.cpus.to_string(),
        "-port".to_string(),
        console_port.to_string(),
        "-netdelay".to_string(),
        "none".to_string(),
        "-netspeed".to_string(),
        cfg.network_speed.clone(),
        "-camera-front".to_string(),
        cfg.camera_front.clone(),
        "-camera-back".to_string(),
        cfg.camera_back.clone(),
    ];
    if cfg.quick_boot {
        args.push("-snapshot".to_string());
        args.push(format!("droidlet-{}", cfg.name));
    } else {
        args.push("-no-snapshot-save".to_string());
    }
    if !cfg.audio {
        args.push("-no-audio".to_string());
    }
    if !cfg.boot_animation {
        args.push("-no-boot-anim".to_string());
    }
    if cfg.headless {
        args.push("-no-window".to_string());
    }
    let gpu = match cfg.gpu {
        GpuMode::Auto => "auto",
        GpuMode::Host => "host",
        GpuMode::Software => "swiftshader_indirect",
        GpuMode::Off => "off",
    };
    args.push("-gpu".to_string());
    args.push(gpu.to_string());
    args
}

/// Spawns the Android SDK emulator window detached with proper SDK & AVD environment vars.
pub fn start_avd_detached(sdk: &SdkInfo, cfg: &InstanceConfig, avd_name: &str) -> Result<u32> {
    let emu = sdk.emulator.as_deref().ok_or_else(|| {
        Error::NotFound(
            "Android emulator binary not installed yet. Run `droidlet setup --sdk-dir D:\\Android\\Sdk`."
                .into(),
        )
    })?;
    let args = build_emulator_args(cfg, avd_name);
    let mut cmd = Command::new(emu);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(root) = &sdk.sdk_root {
        cmd.env("ANDROID_SDK_ROOT", root).env("ANDROID_HOME", root);
    }
    let avd_home = avd_home_dir(sdk.sdk_root.as_deref());
    if avd_home.is_dir() {
        cmd.env("ANDROID_AVD_HOME", avd_home);
    }
    let child = cmd.spawn()?;
    Ok(child.id())
}

/// Sends a live control command to a running Android emulator via `adb emu`.
pub fn emu_control(sdk: &SdkInfo, serial: Option<&str>, emu_args: &[&str]) -> Result<String> {
    let adb = require_adb(sdk)?;
    let mut cmd = Command::new(adb);
    if let Some(s) = serial {
        cmd.args(["-s", s]);
    }
    cmd.arg("emu").args(emu_args);
    let out = cmd.output()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if !out.status.success() {
        return Err(Error::Adb(format!("adb emu failed: {}", text.trim())));
    }
    Ok(text.trim().to_string())
}

/// Builds ultra-lean command-line arguments for `qemu-system-x86_64` when booting a raw/kernel image.
pub fn build_qemu_args(cfg: &InstanceConfig, disk: &Path, whpx_available: bool) -> Vec<String> {
    let mut args = vec![
        "-m".to_string(),
        format!("{}M", cfg.ram_mb),
        "-smp".to_string(),
        cfg.cpus.to_string(),
        "-drive".to_string(),
        format!("file={},format=raw,if=virtio,discard=unmap", disk.display()),
        "-netdev".to_string(),
        format!("user,id=net0,hostfwd=tcp::{}-:5555", cfg.adb_port),
        "-device".to_string(),
        "virtio-net-pci,netdev=net0".to_string(),
        "-no-reboot".to_string(),
    ];
    if cfg.headless {
        args.push("-display".to_string());
        args.push("none".to_string());
    }
    if whpx_available {
        #[cfg(windows)]
        args.extend(["-accel".to_string(), "whpx".to_string()]);
        #[cfg(target_os = "linux")]
        args.extend(["-accel".to_string(), "kvm".to_string()]);
        #[cfg(target_os = "macos")]
        args.extend(["-accel".to_string(), "hvf".to_string()]);
    } else {
        args.extend(["-accel".to_string(), "tcg,thread=multi".to_string()]);
    }
    args
}

fn require_adb(sdk: &SdkInfo) -> Result<&Path> {
    sdk.adb.as_deref().ok_or_else(|| {
        Error::NotFound(
            "adb not found (set ANDROID_HOME or install Android platform-tools)".into(),
        )
    })
}

fn find_sdk_root() -> Option<PathBuf> {
    for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(val) = env::var_os(var) {
            let p = PathBuf::from(val);
            if p.is_dir() {
                return Some(p);
            }
        }
    }
    #[cfg(windows)]
    {
        for fallback in [r"D:\Android\Sdk", r"C:\Android\Sdk"] {
            let p = PathBuf::from(fallback);
            if p.join("emulator").is_dir() || p.join("system-images").is_dir() {
                return Some(p);
            }
        }
        if let Some(local) = env::var_os("LOCALAPPDATA") {
            let p = PathBuf::from(local).join("Android").join("Sdk");
            if p.is_dir() {
                return Some(p);
            }
        }
        let fallback = PathBuf::from(r"C:\Android\Sdk");
        if fallback.is_dir() {
            return Some(fallback);
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = env::var_os("HOME") {
            let mac_sdk = PathBuf::from(&home).join("Library").join("Android").join("sdk");
            if mac_sdk.is_dir() {
                return Some(mac_sdk);
            }
            let alt = PathBuf::from(home).join("Android").join("Sdk");
            if alt.is_dir() {
                return Some(alt);
            }
        }
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        if let Some(home) = env::var_os("HOME") {
            let p = PathBuf::from(home).join("Android").join("Sdk");
            if p.is_dir() {
                return Some(p);
            }
        }
    }
    None
}

fn find_local_sdk_file(rel: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(local) = env::var_os("LOCALAPPDATA") {
            let p = PathBuf::from(local).join("Android").join("Sdk").join(rel);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = rel;
    }
    None
}

fn find_in_path(binary: &str) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    for dir in env::split_paths(&paths) {
        let candidate = dir.join(binary);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn list_subdirs(dir: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Preset;

    #[test]
    fn parses_adb_devices_output() {
        let raw = "\
* daemon not running; starting now at tcp:5037
List of devices attached
emulator-5554\tdevice product:sdk_gphone64 model:Pixel_8
R58N123ABC\toffline transport_id:2
";
        let list = parse_adb_devices(raw);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].serial, "emulator-5554");
        assert_eq!(list[0].state, "device");
        assert_eq!(list[1].serial, "R58N123ABC");
        assert_eq!(list[1].state, "offline");
    }

    #[test]
    fn builds_lean_emulator_flags() {
        let mut cfg = InstanceConfig::from_preset("lite", Preset::UltraLight, 0);
        cfg.headless = true;
        cfg.gpu = GpuMode::Software;
        let args = build_emulator_args(&cfg, "lite");
        assert!(args.contains(&"-no-window".to_string()));
        assert!(args.contains(&"swiftshader_indirect".to_string()));
        assert!(args.contains(&"512".to_string()));
        assert!(args.contains(&"-camera-back".to_string()));
        assert!(args.contains(&"webcam0".to_string()));
        assert!(args.contains(&"-camera-front".to_string()));
    }
}
