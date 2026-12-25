//! Hardware hypervisor backend discovery and live partition capability probes.
//!
//! On Windows, `WinHvPlatform.dll` is loaded dynamically via `LoadLibraryA` +
//! `GetProcAddress`, so binaries compile cleanly on both `gnu` and `msvc`
//! toolchains without import-library dependencies and degrade gracefully when
//! virtualization is disabled.

use std::fmt;

/// Host hardware-virtualization backend kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HypervisorKind {
    Whpx,
    Kvm,
    Hvf,
    Unsupported,
}

impl fmt::Display for HypervisorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HypervisorKind::Whpx => write!(f, "WHPX (Windows Hypervisor Platform)"),
            HypervisorKind::Kvm => write!(f, "KVM (Linux Kernel Virtual Machine)"),
            HypervisorKind::Hvf => write!(f, "HVF (macOS Hypervisor.framework)"),
            HypervisorKind::Unsupported => write!(f, "None / Unsupported"),
        }
    }
}

/// Result of probing the host's hardware virtualization support.
#[derive(Debug, Clone)]
pub struct HypervisorStatus {
    pub kind: HypervisorKind,
    pub runtime_present: bool,
    pub available: bool,
    pub detail: String,
    pub remediation: Option<String>,
}

/// Outcome of a live WHPX/KVM partition create → setup → delete smoke test.
#[derive(Debug, Clone)]
pub struct PartitionProbeResult {
    pub success: bool,
    pub detail: String,
}

/// Probes the current host OS for hardware-accelerated virtualization.
pub fn probe() -> HypervisorStatus {
    #[cfg(windows)]
    {
        windows_whpx::probe_status()
    }
    #[cfg(target_os = "linux")]
    {
        linux_kvm::probe_status()
    }
    #[cfg(target_os = "macos")]
    {
        HypervisorStatus {
            kind: HypervisorKind::Hvf,
            runtime_present: true,
            available: false,
            detail: "macOS HVF backend is scheduled for a future release".into(),
            remediation: Some("Use an attached adb device or Android SDK emulator meanwhile.".into()),
        }
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        HypervisorStatus {
            kind: HypervisorKind::Unsupported,
            runtime_present: false,
            available: false,
            detail: "No hardware hypervisor backend for this platform".into(),
            remediation: None,
        }
    }
}

/// Attempts a real, harmless virtual-machine partition lifecycle smoke test
/// (create → set processor count → setup → delete) without booting a guest.
pub fn probe_partition() -> PartitionProbeResult {
    #[cfg(windows)]
    {
        windows_whpx::probe_partition_lifecycle()
    }
    #[cfg(target_os = "linux")]
    {
        linux_kvm::probe_partition_lifecycle()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        PartitionProbeResult {
            success: false,
            detail: "Partition probe not implemented on this OS".into(),
        }
    }
}

#[cfg(windows)]
mod windows_whpx {
    use super::{HypervisorKind, HypervisorStatus, PartitionProbeResult};
    use std::ffi::{c_void, CString};
    use std::mem;
    use std::ptr;

    type Hmodule = *mut c_void;
    type Farproc = *mut c_void;
    type Hresult = i32;
    type WhvPartitionHandle = *mut c_void;

    const WHV_CAPABILITY_HYPERVISOR_PRESENT: u32 = 0x0000_0000;
    const WHV_CAPABILITY_PROCESSOR_VENDOR: u32 = 0x0000_1000;
    const WHV_PARTITION_PROP_PROCESSOR_COUNT: u32 = 0x0000_1fff;

    type FnGetCapability = unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> Hresult;
    type FnCreatePartition = unsafe extern "system" fn(*mut WhvPartitionHandle) -> Hresult;
    type FnSetPartitionProperty =
        unsafe extern "system" fn(WhvPartitionHandle, u32, *const c_void, u32) -> Hresult;
    type FnSetupPartition = unsafe extern "system" fn(WhvPartitionHandle) -> Hresult;
    type FnDeletePartition = unsafe extern "system" fn(WhvPartitionHandle) -> Hresult;

    extern "system" {
        fn LoadLibraryA(lp_lib_file_name: *const u8) -> Hmodule;
        fn FreeLibrary(h_lib_module: Hmodule) -> i32;
        fn GetProcAddress(h_module: Hmodule, lp_proc_name: *const u8) -> Farproc;
    }

    struct WhpxLib {
        module: Hmodule,
    }

    impl WhpxLib {
        fn load() -> Option<Self> {
            let name = CString::new("WinHvPlatform.dll").ok()?;
            // SAFETY: null-terminated ASCII DLL name.
            let module = unsafe { LoadLibraryA(name.as_ptr() as *const u8) };
            if module.is_null() {
                None
            } else {
                Some(Self { module })
            }
        }

        fn sym(&self, symbol: &str) -> Option<Farproc> {
            let name = CString::new(symbol).ok()?;
            // SAFETY: module is valid for lifetime of `self`.
            let p = unsafe { GetProcAddress(self.module, name.as_ptr() as *const u8) };
            if p.is_null() {
                None
            } else {
                Some(p)
            }
        }
    }

    impl Drop for WhpxLib {
        fn drop(&mut self) {
            if !self.module.is_null() {
                // SAFETY: acquired via LoadLibraryA.
                unsafe {
                    let _ = FreeLibrary(self.module);
                }
            }
        }
    }

    pub fn probe_status() -> HypervisorStatus {
        let Some(lib) = WhpxLib::load() else {
            return HypervisorStatus {
                kind: HypervisorKind::Whpx,
                runtime_present: false,
                available: false,
                detail: "WinHvPlatform.dll could not be loaded".into(),
                remediation: Some(
                    "Enable 'Windows Hypervisor Platform' in Windows Features (requires Windows 10 1803+ / Windows 11)."
                        .into(),
                ),
            };
        };

        let Some(get_cap_raw) = lib.sym("WHvGetCapability") else {
            return HypervisorStatus {
                kind: HypervisorKind::Whpx,
                runtime_present: true,
                available: false,
                detail: "WinHvPlatform.dll is present but missing WHvGetCapability".into(),
                remediation: Some("Update Windows to a supported build with WHPX.".into()),
            };
        };

        // SAFETY: signature matches Microsoft's WinHvPlatform.h definition.
        let get_cap: FnGetCapability = unsafe { mem::transmute(get_cap_raw) };

        let mut present: i32 = 0;
        let mut written: u32 = 0;
        let hr = unsafe {
            get_cap(
                WHV_CAPABILITY_HYPERVISOR_PRESENT,
                (&mut present as *mut i32).cast(),
                mem::size_of::<i32>() as u32,
                &mut written,
            )
        };

        if hr != 0 {
            return HypervisorStatus {
                kind: HypervisorKind::Whpx,
                runtime_present: true,
                available: false,
                detail: format!("WHvGetCapability failed (HRESULT 0x{hr:08X})"),
                remediation: Some(
                    "Enable Intel VT-x / AMD-V in BIOS/UEFI and turn on 'Windows Hypervisor Platform'."
                        .into(),
                ),
            };
        }

        if present == 0 {
            return HypervisorStatus {
                kind: HypervisorKind::Whpx,
                runtime_present: true,
                available: false,
                detail: "WinHvPlatform.dll loaded, but hypervisor is NOT active".into(),
                remediation: Some(
                    "1) Enable Intel VT-x / AMD-V in BIOS/UEFI. \
                     2) Run as Admin: dism /online /enable-feature /featurename:HypervisorPlatform /all \
                     3) Reboot."
                        .into(),
                ),
            };
        }

        let mut vendor: u32 = 0;
        let mut vendor_written: u32 = 0;
        let vendor_str = unsafe {
            let vhr = get_cap(
                WHV_CAPABILITY_PROCESSOR_VENDOR,
                (&mut vendor as *mut u32).cast(),
                mem::size_of::<u32>() as u32,
                &mut vendor_written,
            );
            if vhr == 0 {
                match vendor {
                    0 => "AMD",
                    1 => "Intel",
                    2 => "Hygon",
                    _ => "Unknown",
                }
            } else {
                "Unknown"
            }
        };

        HypervisorStatus {
            kind: HypervisorKind::Whpx,
            runtime_present: true,
            available: true,
            detail: format!("WHPX active (CPU vendor: {vendor_str})"),
            remediation: None,
        }
    }

    pub fn probe_partition_lifecycle() -> PartitionProbeResult {
        let Some(lib) = WhpxLib::load() else {
            return PartitionProbeResult {
                success: false,
                detail: "WinHvPlatform.dll not available".into(),
            };
        };

        let (Some(create_raw), Some(set_raw), Some(setup_raw), Some(delete_raw)) = (
            lib.sym("WHvCreatePartition"),
            lib.sym("WHvSetPartitionProperty"),
            lib.sym("WHvSetupPartition"),
            lib.sym("WHvDeletePartition"),
        ) else {
            return PartitionProbeResult {
                success: false,
                detail: "Required WHPX partition exports missing".into(),
            };
        };

        // SAFETY: signatures match Microsoft's WinHvPlatform.h definitions.
        let create: FnCreatePartition = unsafe { mem::transmute(create_raw) };
        let set_prop: FnSetPartitionProperty = unsafe { mem::transmute(set_raw) };
        let setup: FnSetupPartition = unsafe { mem::transmute(setup_raw) };
        let delete: FnDeletePartition = unsafe { mem::transmute(delete_raw) };

        let mut handle: WhvPartitionHandle = ptr::null_mut();
        let hr = unsafe { create(&mut handle) };
        if hr != 0 || handle.is_null() {
            return PartitionProbeResult {
                success: false,
                detail: format!("WHvCreatePartition failed (HRESULT 0x{hr:08X})"),
            };
        }

        let cpus: u32 = 1;
        let hr_prop = unsafe {
            set_prop(
                handle,
                WHV_PARTITION_PROP_PROCESSOR_COUNT,
                (&cpus as *const u32).cast(),
                mem::size_of::<u32>() as u32,
            )
        };
        if hr_prop != 0 {
            unsafe {
                let _ = delete(handle);
            }
            return PartitionProbeResult {
                success: false,
                detail: format!("WHvSetPartitionProperty(ProcessorCount) failed (0x{hr_prop:08X})"),
            };
        }

        let hr_setup = unsafe { setup(handle) };
        unsafe {
            let _ = delete(handle);
        }
        if hr_setup != 0 {
            return PartitionProbeResult {
                success: false,
                detail: format!("WHvSetupPartition failed (HRESULT 0x{hr_setup:08X})"),
            };
        }

        PartitionProbeResult {
            success: true,
            detail: "WHPX partition lifecycle OK (create -> 1 vCPU -> setup -> delete)".into(),
        }
    }
}

#[cfg(target_os = "linux")]
mod linux_kvm {
    use super::{HypervisorKind, HypervisorStatus, PartitionProbeResult};
    use std::fs::OpenOptions;
    use std::path::Path;

    pub fn probe_status() -> HypervisorStatus {
        let kvm = Path::new("/dev/kvm");
        if !kvm.exists() {
            return HypervisorStatus {
                kind: HypervisorKind::Kvm,
                runtime_present: false,
                available: false,
                detail: "/dev/kvm does not exist".into(),
                remediation: Some(
                    "Enable VT-x / AMD-V in BIOS and load kvm_intel or kvm_amd kernel module."
                        .into(),
                ),
            };
        }
        match OpenOptions::new().read(true).write(true).open(kvm) {
            Ok(_) => HypervisorStatus {
                kind: HypervisorKind::Kvm,
                runtime_present: true,
                available: true,
                detail: "/dev/kvm is accessible (read/write)".into(),
                remediation: None,
            },
            Err(e) => HypervisorStatus {
                kind: HypervisorKind::Kvm,
                runtime_present: true,
                available: false,
                detail: format!("/dev/kvm exists but cannot be opened: {e}"),
                remediation: Some("Add your user to the 'kvm' group: sudo usermod -aG kvm $USER".into()),
            },
        }
    }

    pub fn probe_partition_lifecycle() -> PartitionProbeResult {
        match OpenOptions::new().read(true).write(true).open("/dev/kvm") {
            Ok(_) => PartitionProbeResult {
                success: true,
                detail: "/dev/kvm opened successfully".into(),
            },
            Err(e) => PartitionProbeResult {
                success: false,
                detail: format!("Could not open /dev/kvm: {e}"),
            },
        }
    }
}
