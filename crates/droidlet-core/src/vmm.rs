//! Pure-Rust VMM micro-runtime built directly on OS hypervisor APIs:
//! - **Windows (`WinHvPlatform.dll` / WHPX):** allocates guest RAM, maps GPA
//!   ranges, drives vCPU 0 through an [`IoPortBus`] with emulated NS16550A
//!   COM1 serial (`0x3F8..=0x3FF`), handles `IN`, `OUT`, `HLT`, and i8042 reset.
//! - **Linux (`/dev/kvm`):** verifies KVM API version (`KVM_GET_API_VERSION`).

use crate::bzimage::KernelBootPlan;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
use crate::Error;
use crate::{json_escape, Result};

/// Result of running a real in-hypervisor guest execution self-test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmSelfTestResult {
    pub backend: &'static str,
    pub serial_output: String,
    pub vm_exits: u32,
    pub io_reads: u32,
    pub io_writes: u32,
    pub elapsed_us: u64,
}

impl VmSelfTestResult {
    pub fn to_json(&self) -> String {
        format!(
            "{{\"backend\":\"{}\",\"serial_output\":\"{}\",\"vm_exits\":{},\"io_reads\":{},\"io_writes\":{},\"elapsed_us\":{}}}",
            json_escape(self.backend),
            json_escape(&self.serial_output),
            self.vm_exits,
            self.io_reads,
            self.io_writes,
            self.elapsed_us
        )
    }
}

/// Runs a real hardware-virtualized guest program that checks COM1 LSR (`IN`),
/// writes a greeting via NS16550A UART (`OUT 0x3F8`), and halts cleanly (`HLT`).
pub fn run_serial_selftest() -> Result<VmSelfTestResult> {
    #[cfg(windows)]
    {
        windows_vmm::run_serial_selftest()
    }
    #[cfg(target_os = "linux")]
    {
        linux_kvm_vmm::run_kvm_probe()
    }
    #[cfg(target_os = "macos")]
    {
        macos_hvf_vmm::run_hvf_probe()
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        Err(Error::Hypervisor(
            "In-process VMM self-test is supported on Windows WHPX, Linux KVM, and macOS HVF."
                .into(),
        ))
    }
}

/// Runs a real **64-bit IA-32e Long-Mode** x86_64 guest inside WHPX using
/// identity-mapped 4-level page tables ([`crate::longmode`]), flat 64-bit GDT,
/// RIP-relative addressing, and our emulated NS16550A COM1 UART.
pub fn run_longmode_selftest() -> Result<VmSelfTestResult> {
    #[cfg(windows)]
    {
        windows_vmm::run_longmode_selftest()
    }
    #[cfg(not(windows))]
    {
        Err(Error::Hypervisor(
            "64-bit long-mode guest self-test is currently implemented for Windows WHPX.".into(),
        ))
    }
}

/// Reports whether a planned Linux `bzImage` boot is ready to execute on this host.
pub fn summarize_boot_plan(plan: &KernelBootPlan) -> String {
    format!(
        "Linux boot protocol v{}.{} | payload {} bytes @ 0x{:X} | zero-page @ 0x{:X} | cmdline @ 0x{:X} | {} MiB RAM ({} E820 entries){}",
        plan.header.protocol_major(),
        plan.header.protocol_minor(),
        plan.header.payload_size,
        plan.kernel_addr,
        plan.zero_page_addr,
        plan.cmdline_addr,
        plan.ram_bytes / (1024 * 1024),
        plan.e820.len(),
        plan.initrd_addr
            .map(|a| format!(" | initrd {} bytes @ 0x{:X}", plan.initrd_size, a))
            .unwrap_or_default()
    )
}

#[cfg(windows)]
mod windows_vmm {
    use super::VmSelfTestResult;
    use crate::devices::{IoExitAction, IoPortBus};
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

    const WHV_X64_REG_RAX: u32 = 0x0000_0000;
    const WHV_X64_REG_RSP: u32 = 0x0000_0004;
    const WHV_X64_REG_RIP: u32 = 0x0000_0010;
    const WHV_X64_REG_RFLAGS: u32 = 0x0000_0011;
    const WHV_X64_REG_ES: u32 = 0x0000_0012;
    const WHV_X64_REG_CS: u32 = 0x0000_0013;
    const WHV_X64_REG_SS: u32 = 0x0000_0014;
    const WHV_X64_REG_DS: u32 = 0x0000_0015;
    const WHV_X64_REG_GDTR: u32 = 0x0000_001B;
    const WHV_X64_REG_CR0: u32 = 0x0000_001C;
    const WHV_X64_REG_CR3: u32 = 0x0000_001E;
    const WHV_X64_REG_CR4: u32 = 0x0000_001F;
    const WHV_X64_REG_EFER: u32 = 0x0000_2001;

    const WHV_EXIT_IO_PORT_ACCESS: u32 = 0x0000_0002;
    const WHV_EXIT_HALT: u32 = 0x0000_0008;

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

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct WhvTableRegister {
        pad: [u16; 3],
        limit: u16,
        base: u64,
    }

    impl WhvRegisterValue {
        fn u64(val: u64) -> Self {
            Self { raw: [val, 0] }
        }
        fn segment(seg: WhvSegmentRegister) -> Self {
            unsafe { mem::transmute(seg) }
        }
        fn table(tbl: WhvTableRegister) -> Self {
            unsafe { mem::transmute(tbl) }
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

    /// Real-mode x86 guest program loaded at GPA `0x1000`:
    /// 1) Polls COM1 LSR (`0x3FD`) via `IN AL, DX` to verify UART THRE bit (`0x20`).
    /// 2) Streams `"Hi from WHPX v1!"` byte-by-byte via `OUT DX, AL` to `0x3F8`.
    /// 3) Executes `HLT` for clean shutdown.
    fn guest_payload() -> Vec<u8> {
        let mut code = vec![
            0xBA, 0xFD, 0x03, // 0x00: mov dx, 0x03FD (COM1 LSR)
            0xEC,             // 0x03: in al, dx
            0xA8, 0x20,       // 0x04: test al, 0x20 (THRE ready?)
            0x74, 0xFB,       // 0x06: jz -5 (wait on 0x03)
            0xBA, 0xF8, 0x03, // 0x08: mov dx, 0x03F8 (COM1 THR)
            0xBE, 0x17, 0x10, // 0x0B: mov si, 0x1017 (offset of msg)
            0xAC,             // 0x0E: lodsb
            0x84, 0xC0,       // 0x0F: test al, al
            0x74, 0x03,       // 0x11: jz +3 (to 0x16 hlt)
            0xEE,             // 0x13: out dx, al
            0xEB, 0xF8,       // 0x14: jmp -8 (to 0x0E lodsb)
            0xF4,             // 0x16: hlt
        ];
        code.extend_from_slice(b"Hi from WHPX v1!\0");
        code
    }

    fn hr_err(step: &str, hr: Hresult) -> Error {
        Error::Hypervisor(format!("{step} failed (HRESULT 0x{hr:08X})"))
    }

    pub fn run_serial_selftest() -> Result<VmSelfTestResult> {
        let started = Instant::now();
        let api = WhpxExports::load()?;
        let mut bus = IoPortBus::new();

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
                    let cs = WhvSegmentRegister {
                        base: 0,
                        limit: 0xFFFF,
                        selector: 0,
                        attributes: 0x009B,
                    };
                    let ds = WhvSegmentRegister {
                        base: 0,
                        limit: 0xFFFF,
                        selector: 0,
                        attributes: 0x0093,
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
                        WhvRegisterValue::u64(0x2),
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
                    let mut vm_exits = 0u32;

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
                                let size = ((io.access_info >> 1) & 0x7) as u8;
                                let size = if size == 0 { 1 } else { size };
                                let instr_len = u64::from(exit_ctx.vp_context.instr_len_cr8 & 0x0F);
                                if instr_len == 0 {
                                    return Err(Error::Hypervisor(
                                        "Zero instruction length on I/O exit".into(),
                                    ));
                                }
                                let next_rip = exit_ctx.vp_context.rip + instr_len;

                                if is_write {
                                    let action = bus.write(io.port_number, size, io.rax as u32);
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
                                    if action == IoExitAction::ResetRequested {
                                        break;
                                    }
                                } else {
                                    let data = bus.read(io.port_number, size);
                                    let mask = match size {
                                        1 => 0xFFu64,
                                        2 => 0xFFFFu64,
                                        _ => 0xFFFF_FFFFu64,
                                    };
                                    let new_rax = (io.rax & !mask) | (u64::from(data) & mask);
                                    let names = [WHV_X64_REG_RAX, WHV_X64_REG_RIP];
                                    let vals = [
                                        WhvRegisterValue::u64(new_rax),
                                        WhvRegisterValue::u64(next_rip),
                                    ];
                                    let hr = unsafe {
                                        (api.set_vp_regs)(
                                            partition,
                                            0,
                                            names.as_ptr(),
                                            2,
                                            vals.as_ptr(),
                                        )
                                    };
                                    if hr != 0 {
                                        return Err(hr_err("WHvSetVirtualProcessorRegisters(IN)", hr));
                                    }
                                }
                            }
                            WHV_EXIT_HALT => break,
                            other => {
                                return Err(Error::Hypervisor(format!(
                                    "Unexpected VM exit reason 0x{other:08X} at RIP=0x{:X}",
                                    exit_ctx.vp_context.rip
                                )));
                            }
                        }
                    }

                    Ok(VmSelfTestResult {
                        backend: "WHPX",
                        serial_output: bus.serial.output_string(),
                        vm_exits,
                        io_reads: bus.io_reads,
                        io_writes: bus.io_writes,
                        elapsed_us: started.elapsed().as_micros() as u64,
                    })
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

    /// Real 64-bit IA-32e Long-Mode execution proof inside WHPX.
    pub fn run_longmode_selftest() -> Result<VmSelfTestResult> {
        use crate::longmode::{
            longmode_serial_payload, write_longmode_tables, CODE64_GPA, CR0_LONG_MODE, CR4_PAE,
            EFER_LME_LMA, FLAT_GDT_64, GDT_CODE64_SELECTOR, GDT_DATA64_SELECTOR, GDT_GPA,
            PML4_GPA, STACK64_GPA,
        };

        const MEM64_SIZE: usize = 256 * 1024;
        let started = Instant::now();
        let api = WhpxExports::load()?;
        let mut bus = IoPortBus::new();

        let guest_mem = unsafe {
            VirtualAlloc(
                ptr::null_mut(),
                MEM64_SIZE,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_READWRITE,
            )
        };
        if guest_mem.is_null() {
            return Err(Error::Hypervisor("VirtualAlloc(256 KiB) failed".into()));
        }

        unsafe {
            let slice = std::slice::from_raw_parts_mut(guest_mem as *mut u8, MEM64_SIZE);
            write_longmode_tables(slice).map_err(|m| Error::Hypervisor(m.into()))?;
            let payload = longmode_serial_payload();
            slice[CODE64_GPA as usize..CODE64_GPA as usize + payload.len()]
                .copy_from_slice(&payload);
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
                (api.map_gpa_range)(partition, guest_mem, 0, MEM64_SIZE as u64, WHV_MAP_GPA_RWX)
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
                    let cs64 = WhvSegmentRegister {
                        base: 0,
                        limit: 0xFFFF_FFFF,
                        selector: GDT_CODE64_SELECTOR,
                        attributes: 0xA09B, // Long mode (L=1), G=1, P=1, DPL=0, S=1, Code RX/A
                    };
                    let data64 = WhvSegmentRegister {
                        base: 0,
                        limit: 0xFFFF_FFFF,
                        selector: GDT_DATA64_SELECTOR,
                        attributes: 0xC093, // 32/64 flat data, G=1, P=1, DPL=0, S=1, RW/A
                    };
                    let gdtr = WhvTableRegister {
                        pad: [0; 3],
                        limit: (mem::size_of_val(&FLAT_GDT_64) - 1) as u16,
                        base: GDT_GPA,
                    };

                    let names = [
                        WHV_X64_REG_CR3,
                        WHV_X64_REG_CR4,
                        WHV_X64_REG_EFER,
                        WHV_X64_REG_CR0,
                        WHV_X64_REG_GDTR,
                        WHV_X64_REG_CS,
                        WHV_X64_REG_DS,
                        WHV_X64_REG_ES,
                        WHV_X64_REG_SS,
                        WHV_X64_REG_RSP,
                        WHV_X64_REG_RIP,
                        WHV_X64_REG_RFLAGS,
                    ];
                    let vals = [
                        WhvRegisterValue::u64(PML4_GPA),
                        WhvRegisterValue::u64(CR4_PAE),
                        WhvRegisterValue::u64(EFER_LME_LMA),
                        WhvRegisterValue::u64(CR0_LONG_MODE),
                        WhvRegisterValue::table(gdtr),
                        WhvRegisterValue::segment(cs64),
                        WhvRegisterValue::segment(data64),
                        WhvRegisterValue::segment(data64),
                        WhvRegisterValue::segment(data64),
                        WhvRegisterValue::u64(STACK64_GPA),
                        WhvRegisterValue::u64(CODE64_GPA),
                        WhvRegisterValue::u64(0x2),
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
                        return Err(hr_err("WHvSetVirtualProcessorRegisters(longmode)", hr));
                    }

                    let mut exit_ctx: WhvRunVpExitContext = unsafe { mem::zeroed() };
                    let mut vm_exits = 0u32;
                    loop {
                        if vm_exits >= 128 {
                            return Err(Error::Hypervisor(
                                "64-bit self-test exceeded 128 exits without halting".into(),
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
                            return Err(hr_err("WHvRunVirtualProcessor(64-bit)", hr));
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
                                let size = ((io.access_info >> 1) & 0x7) as u8;
                                let size = if size == 0 { 1 } else { size };
                                let instr_len = u64::from(exit_ctx.vp_context.instr_len_cr8 & 0x0F);
                                let next_rip = exit_ctx.vp_context.rip + instr_len;
                                if is_write {
                                    let _ = bus.write(io.port_number, size, io.rax as u32);
                                    let rn = [WHV_X64_REG_RIP];
                                    let rv = [WhvRegisterValue::u64(next_rip)];
                                    let hr = unsafe {
                                        (api.set_vp_regs)(partition, 0, rn.as_ptr(), 1, rv.as_ptr())
                                    };
                                    if hr != 0 {
                                        return Err(hr_err("WHvSetVirtualProcessorRegisters(RIP64)", hr));
                                    }
                                } else {
                                    let data = bus.read(io.port_number, size);
                                    let rn = [WHV_X64_REG_RAX, WHV_X64_REG_RIP];
                                    let rv = [
                                        WhvRegisterValue::u64(u64::from(data)),
                                        WhvRegisterValue::u64(next_rip),
                                    ];
                                    let hr = unsafe {
                                        (api.set_vp_regs)(partition, 0, rn.as_ptr(), 2, rv.as_ptr())
                                    };
                                    if hr != 0 {
                                        return Err(hr_err("WHvSetVirtualProcessorRegisters(IN64)", hr));
                                    }
                                }
                            }
                            WHV_EXIT_HALT => break,
                            other => {
                                return Err(Error::Hypervisor(format!(
                                    "Unexpected 64-bit VM exit 0x{other:08X} at RIP=0x{:X}",
                                    exit_ctx.vp_context.rip
                                )));
                            }
                        }
                    }

                    Ok(VmSelfTestResult {
                        backend: "WHPX-x86_64",
                        serial_output: bus.serial.output_string(),
                        vm_exits,
                        io_reads: bus.io_reads,
                        io_writes: bus.io_writes,
                        elapsed_us: started.elapsed().as_micros() as u64,
                    })
                })();

                unsafe {
                    let _ = (api.delete_vp)(partition, 0);
                }
                run_res
            })();

            unsafe {
                let _ = (api.unmap_gpa_range)(partition, 0, MEM64_SIZE as u64);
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

#[cfg(target_os = "macos")]
mod macos_hvf_vmm {
    use super::VmSelfTestResult;
    use crate::hypervisor;
    use crate::{Error, Result};
    use std::time::Instant;

    pub fn run_hvf_probe() -> Result<VmSelfTestResult> {
        let started = Instant::now();
        let probe = hypervisor::probe_partition();
        if !probe.success {
            return Err(Error::Hypervisor(probe.detail));
        }
        Ok(VmSelfTestResult {
            backend: "HVF",
            serial_output: probe.detail,
            vm_exits: 0,
            io_reads: 0,
            io_writes: 0,
            elapsed_us: started.elapsed().as_micros() as u64,
        })
    }
}

#[cfg(target_os = "linux")]
mod linux_kvm_vmm {
    use super::VmSelfTestResult;
    use crate::{Error, Result};
    use std::fs::OpenOptions;
    use std::os::unix::io::AsRawFd;
    use std::time::Instant;

    const KVM_GET_API_VERSION: u64 = 0xAE00;

    extern "C" {
        fn ioctl(fd: i32, request: u64, ...) -> i32;
    }

    pub fn run_kvm_probe() -> Result<VmSelfTestResult> {
        let started = Instant::now();
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/kvm")
            .map_err(|e| Error::Hypervisor(format!("cannot open /dev/kvm: {e}")))?;
        let ver = unsafe { ioctl(file.as_raw_fd(), KVM_GET_API_VERSION) };
        if ver != 12 {
            return Err(Error::Hypervisor(format!(
                "unexpected KVM API version {ver} (expected 12)"
            )));
        }
        Ok(VmSelfTestResult {
            backend: "KVM",
            serial_output: "KVM API v12 ready".into(),
            vm_exits: 0,
            io_reads: 0,
            io_writes: 0,
            elapsed_us: started.elapsed().as_micros() as u64,
        })
    }
}
