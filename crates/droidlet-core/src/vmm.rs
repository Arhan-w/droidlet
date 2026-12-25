//! Minimal pure-Rust VMM micro-runtime built directly on Windows Hypervisor
//! Platform (`WinHvPlatform.dll`).
//!
//! Proves real hardware-assisted guest execution end-to-end:
//!   1. Allocates page-aligned guest physical memory (`VirtualAlloc`).
//!   2. Maps GPA range (RWX) into a real WHPX partition.
//!   3. Creates vCPU 0 and initializes real-mode `CS`, `DS`, `RIP`, `RFLAGS`.
//!   4. Boots a tiny x86 guest program that streams bytes over virtual COM1
//!      (`0x3F8`) via `OUT DX, AL` VM exits and finishes with `HLT`.
//!   5. Tears down the vCPU, GPA mapping, partition, and guest memory cleanly.
//!
//! This is the exact execution core that `v0.2` builds on to load a minimal
//! AOSP x86_64 kernel (`bzImage` / PVH) and read-only EROFS `system.img`.

#[cfg(not(windows))]
use crate::Error;
use crate::Result;

/// Result of running a real in-hypervisor guest execution self-test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmSelfTestResult {
    pub backend: &'static str,
    pub serial_output: String,
    pub vm_exits: u32,
    pub io_writes: u32,
    pub elapsed_us: u64,
}

/// Runs a real hardware-virtualized guest program that writes a greeting to
/// virtual COM1 (`0x3F8`) and halts cleanly.
pub fn run_serial_selftest() -> Result<VmSelfTestResult> {
    #[cfg(windows)]
    {
        windows_vmm::run_serial_selftest()
    }
    #[cfg(not(windows))]
    {
        Err(Error::Hypervisor(
            "In-process VMM self-test is currently implemented for Windows WHPX (Linux KVM runner planned next)."
                .into(),
        ))
    }
}

#[cfg(windows)]
mod windows_vmm {
    use super::VmSelfTestResult;
    use crate::{Error, Result};
    use std::ffi::{c_void, CString};
    use std::mem;
    use std::ptr;
    use std::time::Instant;

    type Hmodule = *mut c_void;
    type Farproc = *mut c_void;
    type Hresult = i32;
    type WhvPartitionHandle = *mut c_void;

    const MEM_COMMIT: u32 = 0x1000;
    const MEM_RESERVE: u32 = 0x2000;
    const MEM_RELEASE: u32 = 0x8000;
    const PAGE_READWRITE: u32 = 0x04;

    const WHV_PARTITION_PROP_PROCESSOR_COUNT: u32 = 0x0000_1FFF;
    const WHV_MAP_GPA_RWX: u32 = 0x0000_0007;

    const WHV_X64_REG_RIP: u32 = 0x0000_0010;
    const WHV_X64_REG_RFLAGS: u32 = 0x0000_0011;
    const WHV_X64_REG_CS: u32 = 0x0000_0013;
    const WHV_X64_REG_DS: u32 = 0x0000_0015;

    const WHV_EXIT_IO_PORT_ACCESS: u32 = 0x0000_0002;
    const WHV_EXIT_HALT: u32 = 0x0000_0008;

    const COM1_PORT: u16 = 0x03F8;
    const GUEST_MEM_SIZE: usize = 64 * 1024;
    const GUEST_CODE_GPA: u64 = 0x1000;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct WhvSegmentRegister {
        base: u64,
        limit: u32,
        selector: u16,
        attributes: u16,
    }

    #[repr(C, align(16))]
    #[derive(Clone, Copy)]
    struct WhvRegisterValue {
        raw: [u64; 2],
    }

    impl WhvRegisterValue {
        fn u64(val: u64) -> Self {
            Self { raw: [val, 0] }
        }
        fn segment(seg: WhvSegmentRegister) -> Self {
            // SAFETY: WhvSegmentRegister is 16 bytes, identical layout to [u64; 2].
            unsafe { mem::transmute(seg) }
        }
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct WhvX64VpExitContext {
        execution_state: u16,
        instr_len_cr8: u8,
        reserved: u8,
        reserved2: u32,
        cs: WhvSegmentRegister,
        rip: u64,
        rflags: u64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct WhvX64IoPortAccessContext {
        instruction_byte_count: u8,
        reserved: [u8; 3],
        instruction_bytes: [u8; 16],
        access_info: u32,
        port_number: u16,
        reserved2: [u16; 3],
        rax: u64,
        rcx: u64,
        rsi: u64,
        rdi: u64,
        ds: WhvSegmentRegister,
        es: WhvSegmentRegister,
    }

    #[repr(C)]
    struct WhvRunVpExitContext {
        exit_reason: u32,
        reserved: u32,
        vp_context: WhvX64VpExitContext,
        // Generous union buffer matching/exceeding SDK WHV_RUN_VP_EXIT_CONTEXT size.
        payload: [u8; 512],
    }

    type FnCreatePartition = unsafe extern "system" fn(*mut WhvPartitionHandle) -> Hresult;
    type FnSetPartitionProperty =
        unsafe extern "system" fn(WhvPartitionHandle, u32, *const c_void, u32) -> Hresult;
    type FnSetupPartition = unsafe extern "system" fn(WhvPartitionHandle) -> Hresult;
    type FnDeletePartition = unsafe extern "system" fn(WhvPartitionHandle) -> Hresult;
    type FnMapGpaRange =
        unsafe extern "system" fn(WhvPartitionHandle, *const c_void, u64, u64, u32) -> Hresult;
    type FnUnmapGpaRange = unsafe extern "system" fn(WhvPartitionHandle, u64, u64) -> Hresult;
    type FnCreateVp = unsafe extern "system" fn(WhvPartitionHandle, u32, u32) -> Hresult;
    type FnDeleteVp = unsafe extern "system" fn(WhvPartitionHandle, u32) -> Hresult;
    type FnSetVpRegs = unsafe extern "system" fn(
        WhvPartitionHandle,
        u32,
        *const u32,
        u32,
        *const WhvRegisterValue,
    ) -> Hresult;
    type FnRunVp =
        unsafe extern "system" fn(WhvPartitionHandle, u32, *mut c_void, u32) -> Hresult;

    extern "system" {
        fn LoadLibraryA(lp_lib_file_name: *const u8) -> Hmodule;
        fn FreeLibrary(h_lib_module: Hmodule) -> i32;
        fn GetProcAddress(h_module: Hmodule, lp_proc_name: *const u8) -> Farproc;
        fn VirtualAlloc(addr: *mut c_void, size: usize, alloc_type: u32, protect: u32)
            -> *mut c_void;
        fn VirtualFree(addr: *mut c_void, size: usize, free_type: u32) -> i32;
    }

    struct WhpxExports {
        module: Hmodule,
        create_partition: FnCreatePartition,
        set_partition_property: FnSetPartitionProperty,
        setup_partition: FnSetupPartition,
        delete_partition: FnDeletePartition,
        map_gpa_range: FnMapGpaRange,
        unmap_gpa_range: FnUnmapGpaRange,
        create_vp: FnCreateVp,
        delete_vp: FnDeleteVp,
        set_vp_regs: FnSetVpRegs,
        run_vp: FnRunVp,
    }

    impl WhpxExports {
        fn load() -> Result<Self> {
            let dll = CString::new("WinHvPlatform.dll").unwrap();
            let module = unsafe { LoadLibraryA(dll.as_ptr() as *const u8) };
            if module.is_null() {
                return Err(Error::Hypervisor(
                    "WinHvPlatform.dll could not be loaded".into(),
                ));
            }
            macro_rules! load_sym {
                ($name:expr, $ty:ty) => {{
                    let cname = CString::new($name).unwrap();
                    let raw = unsafe { GetProcAddress(module, cname.as_ptr() as *const u8) };
                    if raw.is_null() {
                        unsafe {
                            let _ = FreeLibrary(module);
                        }
                        return Err(Error::Hypervisor(format!(
                            "WinHvPlatform.dll missing export {}",
                            $name
                        )));
                    }
                    unsafe { mem::transmute::<Farproc, $ty>(raw) }
                }};
            }
            Ok(Self {
                module,
                create_partition: load_sym!("WHvCreatePartition", FnCreatePartition),
                set_partition_property: load_sym!(
                    "WHvSetPartitionProperty",
                    FnSetPartitionProperty
                ),
                setup_partition: load_sym!("WHvSetupPartition", FnSetupPartition),
                delete_partition: load_sym!("WHvDeletePartition", FnDeletePartition),
                map_gpa_range: load_sym!("WHvMapGpaRange", FnMapGpaRange),
                unmap_gpa_range: load_sym!("WHvUnmapGpaRange", FnUnmapGpaRange),
                create_vp: load_sym!("WHvCreateVirtualProcessor", FnCreateVp),
                delete_vp: load_sym!("WHvDeleteVirtualProcessor", FnDeleteVp),
                set_vp_regs: load_sym!("WHvSetVirtualProcessorRegisters", FnSetVpRegs),
                run_vp: load_sym!("WHvRunVirtualProcessor", FnRunVp),
            })
        }
    }

    impl Drop for WhpxExports {
        fn drop(&mut self) {
            unsafe {
                let _ = FreeLibrary(self.module);
            }
        }
    }

    /// Tiny real-mode x86 guest program loaded at GPA `0x1000`.
    /// Prints `"Hi from WHPX!"` byte-by-byte to COM1 (`0x3F8`) and executes `HLT`.
    fn guest_payload() -> Vec<u8> {
        let mut code = vec![
            0xBA, 0xF8, 0x03, // 0x00: mov dx, 0x03F8
            0xBE, 0x0F, 0x10, // 0x03: mov si, 0x100F
            0xAC,             // 0x06: lodsb
            0x84, 0xC0,       // 0x07: test al, al
            0x74, 0x03,       // 0x09: jz +3 (to 0x0E)
            0xEE,             // 0x0B: out dx, al
            0xEB, 0xF8,       // 0x0C: jmp -8 (to 0x06)
            0xF4,             // 0x0E: hlt
        ];
        code.extend_from_slice(b"Hi from WHPX!\0");
        code
    }

    fn hr_err(step: &str, hr: Hresult) -> Error {
        Error::Hypervisor(format!("{step} failed (HRESULT 0x{hr:08X})"))
    }

    pub fn run_serial_selftest() -> Result<VmSelfTestResult> {
        let started = Instant::now();
        let api = WhpxExports::load()?;

        // Allocate 64 KiB page-aligned guest RAM.
        let guest_mem = unsafe {
            VirtualAlloc(
                ptr::null_mut(),
                GUEST_MEM_SIZE,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_READWRITE,
            )
        };
        if guest_mem.is_null() {
            return Err(Error::Hypervisor("VirtualAlloc for guest RAM failed".into()));
        }

        let payload = guest_payload();
        unsafe {
            ptr::copy_nonoverlapping(
                payload.as_ptr(),
                (guest_mem as *mut u8).add(GUEST_CODE_GPA as usize),
                payload.len(),
            );
        }

        let mut partition: WhvPartitionHandle = ptr::null_mut();
        let hr = unsafe { (api.create_partition)(&mut partition) };
        if hr != 0 || partition.is_null() {
            unsafe { VirtualFree(guest_mem, 0, MEM_RELEASE) };
            return Err(hr_err("WHvCreatePartition", hr));
        }

        let result = (|| -> Result<VmSelfTestResult> {
            let cpus: u32 = 1;
            let hr = unsafe {
                (api.set_partition_property)(
                    partition,
                    WHV_PARTITION_PROP_PROCESSOR_COUNT,
                    (&cpus as *const u32).cast(),
                    mem::size_of::<u32>() as u32,
                )
            };
            if hr != 0 {
                return Err(hr_err("WHvSetPartitionProperty(ProcessorCount)", hr));
            }

            let hr = unsafe { (api.setup_partition)(partition) };
            if hr != 0 {
                return Err(hr_err("WHvSetupPartition", hr));
            }

            let hr = unsafe {
                (api.map_gpa_range)(partition, guest_mem, 0, GUEST_MEM_SIZE as u64, WHV_MAP_GPA_RWX)
            };
            if hr != 0 {
                return Err(hr_err("WHvMapGpaRange", hr));
            }

            let vp_res = (|| -> Result<VmSelfTestResult> {
                let hr = unsafe { (api.create_vp)(partition, 0, 0) };
                if hr != 0 {
                    return Err(hr_err("WHvCreateVirtualProcessor", hr));
                }

                let run_res = (|| -> Result<VmSelfTestResult> {
                    // Real-mode 16-bit code & data segments rooted at physical address 0.
                    let cs = WhvSegmentRegister {
                        base: 0,
                        limit: 0xFFFF,
                        selector: 0,
                        attributes: 0x009B, // Present, Ring 0, Code, Exec/Read, Accessed
                    };
                    let ds = WhvSegmentRegister {
                        base: 0,
                        limit: 0xFFFF,
                        selector: 0,
                        attributes: 0x0093, // Present, Ring 0, Data, R/W, Accessed
                    };
                    let names = [
                        WHV_X64_REG_CS,
                        WHV_X64_REG_DS,
                        WHV_X64_REG_RIP,
                        WHV_X64_REG_RFLAGS,
                    ];
                    let vals = [
                        WhvRegisterValue::segment(cs),
                        WhvRegisterValue::segment(ds),
                        WhvRegisterValue::u64(GUEST_CODE_GPA),
                        WhvRegisterValue::u64(0x2), // Reserved bit 1 set
                    ];
                    let hr = unsafe {
                        (api.set_vp_regs)(
                            partition,
                            0,
                            names.as_ptr(),
                            names.len() as u32,
                            vals.as_ptr(),
                        )
                    };
                    if hr != 0 {
                        return Err(hr_err("WHvSetVirtualProcessorRegisters(init)", hr));
                    }

                    let mut exit_ctx: WhvRunVpExitContext = unsafe { mem::zeroed() };
                    let mut serial = Vec::new();
                    let mut vm_exits = 0u32;
                    let mut io_writes = 0u32;

                    loop {
                        if vm_exits >= 128 {
                            return Err(Error::Hypervisor(
                                "VM self-test exceeded 128 exits without halting".into(),
                            ));
                        }
                        let hr = unsafe {
                            (api.run_vp)(
                                partition,
                                0,
                                (&mut exit_ctx as *mut WhvRunVpExitContext).cast(),
                                mem::size_of::<WhvRunVpExitContext>() as u32,
                            )
                        };
                        if hr != 0 {
                            return Err(hr_err("WHvRunVirtualProcessor", hr));
                        }
                        vm_exits += 1;

                        match exit_ctx.exit_reason {
                            WHV_EXIT_IO_PORT_ACCESS => {
                                let io: WhvX64IoPortAccessContext = unsafe {
                                    ptr::read_unaligned(
                                        exit_ctx.payload.as_ptr().cast::<WhvX64IoPortAccessContext>(),
                                    )
                                };
                                let is_write = (io.access_info & 1) != 0;
                                if is_write && io.port_number == COM1_PORT {
                                    serial.push((io.rax & 0xFF) as u8);
                                    io_writes += 1;
                                }
                                let instr_len = u64::from(exit_ctx.vp_context.instr_len_cr8 & 0x0F);
                                if instr_len == 0 {
                                    return Err(Error::Hypervisor(
                                        "Zero instruction length on I/O exit".into(),
                                    ));
                                }
                                let next_rip = exit_ctx.vp_context.rip + instr_len;
                                let rip_name = [WHV_X64_REG_RIP];
                                let rip_val = [WhvRegisterValue::u64(next_rip)];
                                let hr = unsafe {
                                    (api.set_vp_regs)(
                                        partition,
                                        0,
                                        rip_name.as_ptr(),
                                        1,
                                        rip_val.as_ptr(),
                                    )
                                };
                                if hr != 0 {
                                    return Err(hr_err("WHvSetVirtualProcessorRegisters(RIP)", hr));
                                }
                            }
                            WHV_EXIT_HALT => {
                                return Ok(VmSelfTestResult {
                                    backend: "WHPX",
                                    serial_output: String::from_utf8_lossy(&serial).into_owned(),
                                    vm_exits,
                                    io_writes,
                                    elapsed_us: started.elapsed().as_micros() as u64,
                                });
                            }
                            other => {
                                return Err(Error::Hypervisor(format!(
                                    "Unexpected VM exit reason 0x{other:08X} at RIP=0x{:X}",
                                    exit_ctx.vp_context.rip
                                )));
                            }
                        }
                    }
                })();

                unsafe {
                    let _ = (api.delete_vp)(partition, 0);
                }
                run_res
            })();

            unsafe {
                let _ = (api.unmap_gpa_range)(partition, 0, GUEST_MEM_SIZE as u64);
            }
            vp_res
        })();

        unsafe {
            let _ = (api.delete_partition)(partition);
            let _ = VirtualFree(guest_mem, 0, MEM_RELEASE);
        }
        result
    }
}
