//! Linux x86 Boot Protocol (`bzImage`) parser, E820 map builder, and zero-page
//! (`boot_params`) generator for booting minimal Linux / AOSP kernels.

use crate::{Error, Result};
use std::fs;
use std::path::Path;

pub const LINUX_BOOT_FLAG_MAGIC: u16 = 0xAA55;
pub const LINUX_HDRS_MAGIC: u32 = 0x5372_6448; // "HdrS"
pub const DEFAULT_KERNEL_LOAD_ADDR: u64 = 0x0010_0000; // 1 MiB
pub const DEFAULT_ZERO_PAGE_ADDR: u64 = 0x0001_0000;
pub const DEFAULT_CMDLINE_ADDR: u64 = 0x0002_0000;
pub const DEFAULT_INITRD_ADDR: u64 = 0x0400_0000; // 64 MiB

pub const E820_RAM: u32 = 1;
pub const E820_RESERVED: u32 = 2;

/// Parsed metadata from a Linux x86 `bzImage` setup header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BzImageHeader {
    pub setup_sects: u8,
    pub protocol_version: u16,
    pub loadflags: u8,
    pub relocatable_kernel: bool,
    pub code32_start: u32,
    pub pref_address: u64,
    pub initrd_addr_max: u32,
    pub cmdline_size: u32,
    pub payload_offset: usize,
    pub payload_size: usize,
    pub total_size: usize,
}

impl BzImageHeader {
    pub fn is_loaded_high(&self) -> bool {
        (self.loadflags & 0x01) != 0
    }

    pub fn protocol_major(&self) -> u8 {
        (self.protocol_version >> 8) as u8
    }

    pub fn protocol_minor(&self) -> u8 {
        (self.protocol_version & 0xFF) as u8
    }
}

/// E820 physical memory map entry written into the Linux `boot_params` zero-page.
#[repr(C, packed)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct E820Entry {
    pub addr: u64,
    pub size: u64,
    pub kind: u32,
}

/// Complete planned memory layout for booting a Linux kernel inside a guest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KernelBootPlan {
    pub header: BzImageHeader,
    pub ram_bytes: u64,
    pub zero_page_addr: u64,
    pub cmdline_addr: u64,
    pub kernel_addr: u64,
    pub initrd_addr: Option<u64>,
    pub initrd_size: u64,
    pub cmdline: String,
    pub e820: Vec<E820Entry>,
}

/// Parses and validates a Linux x86 `bzImage` from raw bytes.
pub fn parse_bzimage(data: &[u8]) -> Result<BzImageHeader> {
    if data.len() < 0x268 {
        return Err(Error::InvalidInput(format!(
            "bzImage too small ({} bytes; need at least 0x268)",
            data.len()
        )));
    }
    let boot_flag = read_u16(data, 0x1FE);
    if boot_flag != LINUX_BOOT_FLAG_MAGIC {
        return Err(Error::InvalidInput(format!(
            "invalid boot_flag 0x{boot_flag:04X} (expected 0xAA55)"
        )));
    }
    let magic = read_u32(data, 0x202);
    if magic != LINUX_HDRS_MAGIC {
        return Err(Error::InvalidInput(format!(
            "invalid Linux header magic 0x{magic:08X} (expected 'HdrS' / 0x53726448)"
        )));
    }

    let raw_sects = data[0x1F1];
    let setup_sects = if raw_sects == 0 { 4 } else { raw_sects };
    let payload_offset = (usize::from(setup_sects) + 1) * 512;
    if payload_offset >= data.len() {
        return Err(Error::InvalidInput(format!(
            "setup_sects ({setup_sects}) exceeds image length ({} bytes)",
            data.len()
        )));
    }

    let protocol_version = read_u16(data, 0x206);
    let loadflags = data[0x211];
    let code32_start = read_u32(data, 0x214);
    let initrd_addr_max = read_u32(data, 0x22C);
    let relocatable_kernel = data[0x234] != 0;
    let cmdline_size = read_u32(data, 0x238);
    let pref_address = read_u64(data, 0x258);

    Ok(BzImageHeader {
        setup_sects,
        protocol_version,
        loadflags,
        relocatable_kernel,
        code32_start,
        pref_address,
        initrd_addr_max,
        cmdline_size,
        payload_offset,
        payload_size: data.len() - payload_offset,
        total_size: data.len(),
    })
}

/// Reads and inspects a `bzImage` file from disk.
pub fn inspect_bzimage_file(path: &Path) -> Result<BzImageHeader> {
    let bytes = fs::read(path)?;
    parse_bzimage(&bytes)
}

/// Builds a standard E820 memory map for `ram_mb` MiB of guest memory.
pub fn build_e820_map(ram_mb: u32) -> Vec<E820Entry> {
    let total = u64::from(ram_mb) * 1024 * 1024;
    let mut map = vec![
        E820Entry {
            addr: 0x0000_0000,
            size: 0x0009_FC00, // low usable RAM below EBDA
            kind: E820_RAM,
        },
        E820Entry {
            addr: 0x0009_FC00,
            size: 0x0006_0400, // EBDA + VGA/ROMBIOS reserved hole
            kind: E820_RESERVED,
        },
    ];
    if total > DEFAULT_KERNEL_LOAD_ADDR {
        map.push(E820Entry {
            addr: DEFAULT_KERNEL_LOAD_ADDR,
            size: total - DEFAULT_KERNEL_LOAD_ADDR,
            kind: E820_RAM,
        });
    }
    map
}

/// Plans guest addresses, E820 table, and validates command-line limits.
pub fn plan_boot(
    header: BzImageHeader,
    ram_mb: u32,
    cmdline: &str,
    initrd_size: u64,
) -> Result<KernelBootPlan> {
    let ram_bytes = u64::from(ram_mb) * 1024 * 1024;
    if ram_mb < 64 {
        return Err(Error::InvalidInput(format!(
            "guest RAM ({ram_mb} MiB) too small for Linux kernel boot (min 64 MiB)"
        )));
    }
    if header.cmdline_size > 0 && cmdline.len() > header.cmdline_size as usize {
        return Err(Error::InvalidInput(format!(
            "cmdline length ({}) exceeds kernel limit ({})",
            cmdline.len(),
            header.cmdline_size
        )));
    }
    let kernel_addr = if header.is_loaded_high() {
        DEFAULT_KERNEL_LOAD_ADDR
    } else {
        0x10_000
    };
    if kernel_addr + header.payload_size as u64 > ram_bytes {
        return Err(Error::InvalidInput(
            "kernel payload does not fit inside configured guest RAM".into(),
        ));
    }

    let initrd_addr = if initrd_size > 0 {
        let addr = DEFAULT_INITRD_ADDR;
        if addr + initrd_size > ram_bytes {
            return Err(Error::InvalidInput(
                "initrd does not fit at 64 MiB inside configured guest RAM".into(),
            ));
        }
        Some(addr)
    } else {
        None
    };

    Ok(KernelBootPlan {
        header,
        ram_bytes,
        zero_page_addr: DEFAULT_ZERO_PAGE_ADDR,
        cmdline_addr: DEFAULT_CMDLINE_ADDR,
        kernel_addr,
        initrd_addr,
        initrd_size,
        cmdline: cmdline.to_string(),
        e820: build_e820_map(ram_mb),
    })
}

/// Constructs the 4 KiB Linux `boot_params` zero-page buffer from a [`KernelBootPlan`].
pub fn build_zero_page(raw_bzimage: &[u8], plan: &KernelBootPlan) -> Result<[u8; 4096]> {
    let mut zp = [0u8; 4096];
    let copy_end = raw_bzimage.len().min(0x290);
    if copy_end > 0x1F1 {
        zp[0x1F1..copy_end].copy_from_slice(&raw_bzimage[0x1F1..copy_end]);
    }
    // type_of_loader = 0xFF (custom/undefined loader)
    zp[0x210] = 0xFF;
    // loadflags |= CAN_USE_HEAP (0x80)
    zp[0x211] |= 0x80;
    // cmd_line_ptr
    write_u32(&mut zp, 0x228, plan.cmdline_addr as u32);
    // ramdisk_image / ramdisk_size
    if let Some(addr) = plan.initrd_addr {
        write_u32(&mut zp, 0x218, addr as u32);
        write_u32(&mut zp, 0x21C, plan.initrd_size as u32);
    }
    // e820_entries count at offset 0x1E8, table at offset 0x2D0 (20 bytes each)
    let count = plan.e820.len().min(128);
    zp[0x1E8] = count as u8;
    for (i, entry) in plan.e820.iter().take(count).enumerate() {
        let base = 0x2D0 + i * 20;
        let addr = entry.addr;
        let size = entry.size;
        let kind = entry.kind;
        write_u64(&mut zp, base, addr);
        write_u64(&mut zp, base + 8, size);
        write_u32(&mut zp, base + 16, kind);
    }
    Ok(zp)
}

fn read_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}
fn read_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}
fn read_u64(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        b[off],
        b[off + 1],
        b[off + 2],
        b[off + 3],
        b[off + 4],
        b[off + 5],
        b[off + 6],
        b[off + 7],
    ])
}
fn write_u32(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}
fn write_u64(b: &mut [u8], off: usize, v: u64) {
    b[off..off + 8].copy_from_slice(&v.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_bzimage() -> Vec<u8> {
        let mut img = vec![0u8; 4096];
        img[0x1F1] = 2; // 2 setup sectors -> payload at (2+1)*512 = 1536
        img[0x1FE..0x200].copy_from_slice(&LINUX_BOOT_FLAG_MAGIC.to_le_bytes());
        img[0x202..0x206].copy_from_slice(&LINUX_HDRS_MAGIC.to_le_bytes());
        img[0x206..0x208].copy_from_slice(&0x020Fu16.to_le_bytes()); // protocol 2.15
        img[0x211] = 0x01; // LOADED_HIGH
        img[0x234] = 1; // relocatable
        img[0x238..0x23C].copy_from_slice(&2048u32.to_le_bytes());
        img[0x258..0x260].copy_from_slice(&0x0100_0000u64.to_le_bytes());
        img
    }

    #[test]
    fn parses_valid_bzimage_and_builds_zero_page() {
        let raw = synthetic_bzimage();
        let hdr = parse_bzimage(&raw).expect("bzImage parse failed");
        assert_eq!(hdr.setup_sects, 2);
        assert_eq!(hdr.protocol_major(), 2);
        assert_eq!(hdr.protocol_minor(), 15);
        assert!(hdr.is_loaded_high());
        assert!(hdr.relocatable_kernel);
        assert_eq!(hdr.payload_offset, 1536);

        let plan = plan_boot(hdr, 512, "console=ttyS0 earlyprintk=serial", 1024).unwrap();
        assert_eq!(plan.e820.len(), 3);
        let zp = build_zero_page(&raw, &plan).unwrap();
        assert_eq!(zp[0x210], 0xFF);
        assert_eq!(zp[0x1E8], 3);
        assert_eq!(read_u32(&zp, 0x228), DEFAULT_CMDLINE_ADDR as u32);
        assert_eq!(read_u32(&zp, 0x218), DEFAULT_INITRD_ADDR as u32);
        assert_eq!(read_u32(&zp, 0x21C), 1024);
    }

    #[test]
    fn rejects_invalid_magic() {
        let bad = vec![0u8; 1024];
        assert!(parse_bzimage(&bad).is_err());
    }
}
