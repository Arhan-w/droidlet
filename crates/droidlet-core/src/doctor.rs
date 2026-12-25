//! Real host diagnostics (CPU, RAM, free disk, hypervisor, Android SDK) and preset advisor.

use crate::adb::{discover_sdk, SdkInfo};
use crate::config::Preset;
use crate::hypervisor::{self, HypervisorStatus};
use crate::{data_dir, json_escape};
use std::env;
use std::path::Path;
use std::thread;

/// Snapshot of host machine capabilities relevant to running lightweight Android instances.
#[derive(Debug, Clone)]
pub struct HostReport {
    pub os: &'static str,
    pub arch: &'static str,
    pub cpu_threads: usize,
    pub total_ram_mb: Option<u64>,
    pub avail_ram_mb: Option<u64>,
    pub free_disk_mb: Option<u64>,
    pub hypervisor: HypervisorStatus,
    pub sdk: SdkInfo,
    pub recommended_preset: Preset,
    pub notes: Vec<String>,
}

impl HostReport {
    /// Serializes the report as compact JSON for CI/tooling integration.
    pub fn to_json(&self) -> String {
        let total_ram = opt_u64_json(self.total_ram_mb);
        let avail_ram = opt_u64_json(self.avail_ram_mb);
        let free_disk = opt_u64_json(self.free_disk_mb);
        let sdk_root = opt_str_json(self.sdk.sdk_root.as_deref().map(|p| p.to_string_lossy().to_string()));
        let adb = opt_str_json(self.sdk.adb.as_deref().map(|p| p.to_string_lossy().to_string()));
        let emulator = opt_str_json(self.sdk.emulator.as_deref().map(|p| p.to_string_lossy().to_string()));
        let qemu = opt_str_json(self.sdk.qemu.as_deref().map(|p| p.to_string_lossy().to_string()));
        let notes = self
            .notes
            .iter()
            .map(|n| format!("\"{}\"", json_escape(n)))
            .collect::<Vec<_>>()
            .join(",");

        format!(
            "{{\"os\":\"{}\",\"arch\":\"{}\",\"cpu_threads\":{},\"total_ram_mb\":{},\"avail_ram_mb\":{},\"free_disk_mb\":{},\"hypervisor\":{{\"kind\":\"{}\",\"runtime_present\":{},\"available\":{},\"detail\":\"{}\"}},\"sdk\":{{\"root\":{},\"adb\":{},\"emulator\":{},\"qemu\":{},\"platforms\":{},\"system_images\":{}}},\"recommended_preset\":\"{}\",\"notes\":[{}]}}",
            self.os,
            self.arch,
            self.cpu_threads,
            total_ram,
            avail_ram,
            free_disk,
            json_escape(&self.hypervisor.kind.to_string()),
            self.hypervisor.runtime_present,
            self.hypervisor.available,
            json_escape(&self.hypervisor.detail),
            sdk_root,
            adb,
            emulator,
            qemu,
            self.sdk.platforms.len(),
            self.sdk.system_images.len(),
            self.recommended_preset.as_str(),
            notes,
        )
    }
}

/// Collects a live diagnostic report of the current host.
pub fn run_doctor() -> HostReport {
    let cpu_threads = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    let (total_ram_mb, avail_ram_mb) = query_memory_mb();
    let free_disk_mb = query_free_disk_mb(&data_dir());
    let hypervisor = hypervisor::probe();
    let sdk = discover_sdk();

    let recommended_preset = match total_ram_mb {
        Some(mb) if mb >= 14_000 => Preset::Balanced,
        Some(mb) if mb >= 7_000 => Preset::Dev,
        _ => Preset::UltraLight,
    };

    let mut notes = Vec::new();
    if let Some(total) = total_ram_mb {
        if total < 6_000 {
            notes.push(format!(
                "Low host RAM ({total} MiB): use 'ultra-light' preset (512 MiB) or headless mode."
            ));
        }
    }
    if let Some(free) = free_disk_mb {
        if free < 2_048 {
            notes.push(format!(
                "Low free disk ({free} MiB): keep sparse userdata disks small and avoid downloading heavy GMS system images."
            ));
        }
    }
    if !hypervisor.available {
        if let Some(rem) = &hypervisor.remediation {
            notes.push(format!("Virtualization inactive: {rem}"));
        }
    }
    if sdk.adb.is_none() {
        notes.push("adb not found: install Android platform-tools or set ANDROID_HOME.".into());
    }
    if sdk.emulator.is_none() && sdk.qemu.is_none() {
        notes.push("No guest runner (emulator/qemu) found yet. Native WHPX/KVM VMM is targeted for v0.2; you can still manage instances, sparse disks, keymaps, and adb devices today.".into());
    }

    HostReport {
        os: env::consts::OS,
        arch: env::consts::ARCH,
        cpu_threads,
        total_ram_mb,
        avail_ram_mb,
        free_disk_mb,
        hypervisor,
        sdk,
        recommended_preset,
        notes,
    }
}

fn opt_u64_json(v: Option<u64>) -> String {
    match v {
        Some(n) => n.to_string(),
        None => "null".to_string(),
    }
}

fn opt_str_json(v: Option<String>) -> String {
    match v {
        Some(s) => format!("\"{}\"", json_escape(&s)),
        None => "null".to_string(),
    }
}

#[cfg(windows)]
fn query_memory_mb() -> (Option<u64>, Option<u64>) {
    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }

    extern "system" {
        fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
    }

    let mut status = MemoryStatusEx {
        dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
        dw_memory_load: 0,
        ull_total_phys: 0,
        ull_avail_phys: 0,
        ull_total_page_file: 0,
        ull_avail_page_file: 0,
        ull_total_virtual: 0,
        ull_avail_virtual: 0,
        ull_avail_extended_virtual: 0,
    };

    // SAFETY: valid initialized struct with dw_length set.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok != 0 {
        (
            Some(status.ull_total_phys / (1024 * 1024)),
            Some(status.ull_avail_phys / (1024 * 1024)),
        )
    } else {
        (None, None)
    }
}

#[cfg(target_os = "linux")]
fn query_memory_mb() -> (Option<u64>, Option<u64>) {
    let Ok(content) = std::fs::read_to_string("/proc/meminfo") else {
        return (None, None);
    };
    let mut total_kb = None;
    let mut avail_kb = None;
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest.split_whitespace().next().and_then(|s| s.parse::<u64>().ok());
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            avail_kb = rest.split_whitespace().next().and_then(|s| s.parse::<u64>().ok());
        }
    }
    (total_kb.map(|k| k / 1024), avail_kb.map(|k| k / 1024))
}

#[cfg(target_os = "macos")]
fn query_memory_mb() -> (Option<u64>, Option<u64>) {
    use std::ffi::{c_char, c_void, CString};
    use std::mem;
    use std::ptr;

    extern "C" {
        fn sysctlbyname(
            name: *const c_char,
            oldp: *mut c_void,
            oldlenp: *mut usize,
            newp: *const c_void,
            newlen: usize,
        ) -> i32;
    }

    let Ok(name) = CString::new("hw.memsize") else {
        return (None, None);
    };
    let mut mem_bytes: u64 = 0;
    let mut size = mem::size_of::<u64>();
    let rc = unsafe {
        sysctlbyname(
            name.as_ptr(),
            (&mut mem_bytes as *mut u64).cast(),
            &mut size,
            ptr::null(),
            0,
        )
    };
    if rc != 0 {
        return (None, None);
    }
    let total_mb = mem_bytes / (1024 * 1024);

    // Best-effort available estimate via `vm_stat` (free + inactive + speculative pages).
    let avail_mb = std::process::Command::new("vm_stat")
        .output()
        .ok()
        .and_then(|out| parse_macos_vm_stat(&String::from_utf8_lossy(&out.stdout)));
    (Some(total_mb), avail_mb)
}

#[cfg(any(target_os = "macos", test))]
fn parse_macos_vm_stat(raw: &str) -> Option<u64> {
    let mut page_size: u64 = 4096;
    let mut free_pages: u64 = 0;
    for line in raw.lines() {
        if let Some(rest) = line.split("page size of ").nth(1) {
            if let Some(n) = rest.split_whitespace().next().and_then(|s| s.parse().ok()) {
                page_size = n;
            }
        }
        if line.starts_with("Pages free:")
            || line.starts_with("Pages inactive:")
            || line.starts_with("Pages speculative:")
        {
            if let Some(val) = line.split(':').nth(1) {
                let digits: String = val.chars().filter(|c| c.is_ascii_digit()).collect();
                if let Ok(n) = digits.parse::<u64>() {
                    free_pages = free_pages.saturating_add(n);
                }
            }
        }
    }
    if free_pages == 0 {
        None
    } else {
        Some((free_pages.saturating_mul(page_size)) / (1024 * 1024))
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn query_memory_mb() -> (Option<u64>, Option<u64>) {
    (None, None)
}

#[cfg(windows)]
fn query_free_disk_mb(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;

    extern "system" {
        fn GetDiskFreeSpaceExW(
            lp_directory_name: *const u16,
            lp_free_bytes_available_to_caller: *mut u64,
            lp_total_number_of_bytes: *mut u64,
            lp_total_number_of_free_bytes: *mut u64,
        ) -> i32;
    }

    // Walk up until we find an existing directory (so new data_dir still works).
    let mut probe_dir = path;
    while !probe_dir.exists() {
        probe_dir = probe_dir.parent()?;
    }

    let wide: Vec<u16> = probe_dir.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut free_avail: u64 = 0;
    let mut total: u64 = 0;
    let mut total_free: u64 = 0;

    let ok = unsafe {
        GetDiskFreeSpaceExW(wide.as_ptr(), &mut free_avail, &mut total, &mut total_free)
    };
    if ok != 0 {
        Some(free_avail / (1024 * 1024))
    } else {
        None
    }
}

#[cfg(not(windows))]
fn query_free_disk_mb(path: &Path) -> Option<u64> {
    let mut probe_dir = path;
    while !probe_dir.exists() {
        probe_dir = probe_dir.parent()?;
    }
    let out = std::process::Command::new("df")
        .args(["-Pk"])
        .arg(probe_dir)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let data_line = text.lines().nth(1)?;
    let avail_kb: u64 = data_line.split_whitespace().nth(3)?.parse().ok()?;
    Some(avail_kb / 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_macos_vm_stat_output() {
        let sample = "\
Mach Virtual Memory Statistics: (page size of 16384 bytes)
Pages free:                               10240.
Pages inactive:                           20480.
Pages speculative:                         2048.
";
        // (10240 + 20480 + 2048) * 16384 / 1048576 = 512 MiB
        assert_eq!(parse_macos_vm_stat(sample), Some(512));
    }
}
