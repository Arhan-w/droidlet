//! Pure-Rust x86_64 64-bit long-mode boot structures for `droidlet v2.0`.
//!
//! Builds identity-mapped 4-level page tables (`PML4 -> PDPT -> PD` with 2 MiB
//! huge pages covering the first 1 GiB of guest physical memory) plus a minimal
//! flat 64-bit GDT (`null`, `0x08` kernel code, `0x10` kernel data).
//!
//! These are the exact structures required by the Linux x86_64 64-bit boot
//! entry protocol (`startup_64`) on WHPX and KVM.

/// Default guest-physical layout for 64-bit long-mode execution.
pub const GDT_GPA: u64 = 0x0500;
pub const PML4_GPA: u64 = 0x9000;
pub const PDPT_GPA: u64 = 0xA000;
pub const PD_GPA: u64 = 0xB000;
pub const CODE64_GPA: u64 = 0x1_0000;
pub const STACK64_GPA: u64 = 0x2_0000;

/// Control register & EFER bits for IA-32e (64-bit) long mode.
pub const CR0_LONG_MODE: u64 = 0x8001_0033; // PG | WP | NE | ET | MP | PE
pub const CR4_PAE: u64 = 1 << 5;
pub const EFER_LME_LMA: u64 = (1 << 8) | (1 << 10); // LME | LMA

/// GDT segment selectors.
pub const GDT_CODE64_SELECTOR: u16 = 0x08;
pub const GDT_DATA64_SELECTOR: u16 = 0x10;

/// Minimal 3-entry flat 64-bit GDT (`null`, `code64`, `data64`).
pub const FLAT_GDT_64: [u64; 3] = [
    0x0000_0000_0000_0000, // 0x00: Null descriptor
    0x00AF_9B00_0000_FFFF, // 0x08: 64-bit code (G=1, L=1, P=1, DPL=0, S=1, RX/A)
    0x00CF_9300_0000_FFFF, // 0x10: 64-bit data (G=1, B=1, P=1, DPL=0, S=1, RW/A)
];

/// Writes identity-mapped 4-level page tables (1 GiB via 512 × 2 MiB pages) and
/// the minimal flat 64-bit GDT into `guest_mem`.
///
/// Requires `guest_mem.len() >= 0xC000` (48 KiB).
pub fn write_longmode_tables(guest_mem: &mut [u8]) -> Result<(), &'static str> {
    if guest_mem.len() < 0xC000 {
        return Err("guest memory too small for long-mode tables (need >= 48 KiB)");
    }

    // Write GDT at GDT_GPA (0x0500)
    for (i, entry) in FLAT_GDT_64.iter().enumerate() {
        write_u64(guest_mem, GDT_GPA as usize + i * 8, *entry);
    }

    // Zero PML4, PDPT, PD (3 × 4 KiB pages)
    guest_mem[PML4_GPA as usize..PML4_GPA as usize + 0x3000].fill(0);

    // PML4[0] -> PDPT | Present | Writable
    write_u64(guest_mem, PML4_GPA as usize, PDPT_GPA | 0x03);
    // PDPT[0] -> PD | Present | Writable
    write_u64(guest_mem, PDPT_GPA as usize, PD_GPA | 0x03);
    // PD[0..512] -> 2 MiB identity-mapped huge pages (Present | Writable | PS)
    for i in 0u64..512 {
        let entry = (i * 0x0020_0000) | 0x83;
        write_u64(guest_mem, PD_GPA as usize + (i as usize) * 8, entry);
    }
    Ok(())
}

/// 64-bit `x86_64` machine-code guest payload loaded at [`CODE64_GPA`]:
/// writes `"Hi from 64-bit WHPX!"` over COM1 (`0x3F8`) using RIP-relative
/// addressing (`lea rsi, [rip + disp32]`) and executes `HLT`.
pub fn longmode_serial_payload() -> Vec<u8> {
    let mut code = vec![
        0x48, 0xC7, 0xC2, 0xF8, 0x03, 0x00, 0x00, // 0x00: mov rdx, 0x3F8
        0x48, 0x8D, 0x35, 0x0D, 0x00, 0x00, 0x00, // 0x07: lea rsi, [rip + 0x0D] -> 0x1B
        0xAC,                                     // 0x0E: lodsb
        0x84, 0xC0,                               // 0x0F: test al, al
        0x74, 0x03,                               // 0x11: jz +3 -> 0x16 (hlt)
        0xEE,                                     // 0x13: out dx, al
        0xEB, 0xF8,                               // 0x14: jmp -8 -> 0x0E (lodsb)
        0xF4,                                     // 0x16: hlt
        0x90, 0x90, 0x90, 0x90,                   // 0x17..0x1A: alignment NOPs
    ];
    code.extend_from_slice(b"Hi from 64-bit WHPX!\0");
    code
}

fn write_u64(buf: &mut [u8], off: usize, val: u64) {
    buf[off..off + 8].copy_from_slice(&val.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_valid_1gib_identity_page_tables() {
        let mut mem = vec![0u8; 0x1_0000];
        write_longmode_tables(&mut mem).unwrap();
        let read_u64 = |off: usize| u64::from_le_bytes(mem[off..off + 8].try_into().unwrap());
        assert_eq!(read_u64(GDT_GPA as usize + 8), FLAT_GDT_64[1]);
        assert_eq!(read_u64(PML4_GPA as usize), PDPT_GPA | 0x03);
        assert_eq!(read_u64(PDPT_GPA as usize), PD_GPA | 0x03);
        assert_eq!(read_u64(PD_GPA as usize), 0x83);
        assert_eq!(read_u64(PD_GPA as usize + 511 * 8), (511 * 0x0020_0000) | 0x83);
    }

    #[test]
    fn longmode_payload_rip_relative_offset_matches_message() {
        let code = longmode_serial_payload();
        assert_eq!(&code[0x1B..0x1B + 20], b"Hi from 64-bit WHPX!");
        assert_eq!(code[0x1B + 20], 0);
    }
}
