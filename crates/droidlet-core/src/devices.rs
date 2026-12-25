//! Lightweight emulated PC/virtio device bus for `droidlet`'s pure-Rust VMM.
//!
//! Provides:
//! - [`Uart16550`] — COM1 (`0x3F8..=0x3FF`) serial console with `DLAB`, `LSR`,
//!   `IER`, `IIR`, `LCR`, `MCR`, `SCR`, RX FIFO, and TX capture buffer.
//! - [`IoPortBus`] — routes x86 `IN` / `OUT` VM exits across COM1, PIC 8259,
//!   CMOS/RTC, i8042 reset (`0x64` -> `0xFE`), and POST debug port `0x80`.
//! - [`VirtioMmioDevice`] — `virtio-mmio` v2 register skeleton (`magic = "virt"`,
//!   version `2`, device/vendor IDs, queue negotiation) ready for `virtio-blk` /
//!   `virtio-input` backends.

use std::collections::VecDeque;

pub const COM1_BASE: u16 = 0x03F8;
pub const COM1_END: u16 = 0x03FF;
pub const POST_PORT: u16 = 0x0080;
pub const I8042_CMD_PORT: u16 = 0x0064;
pub const CMOS_ADDR_PORT: u16 = 0x0070;
pub const CMOS_DATA_PORT: u16 = 0x0071;
pub const PIC1_CMD: u16 = 0x0020;
pub const PIC1_DATA: u16 = 0x0021;
pub const PIC2_CMD: u16 = 0x00A0;
pub const PIC2_DATA: u16 = 0x00A1;

/// Emulated NS16550A UART suitable for Linux `earlyprintk=serial,ttyS0`.
#[derive(Debug, Clone)]
pub struct Uart16550 {
    tx_buffer: Vec<u8>,
    rx_queue: VecDeque<u8>,
    ier: u8,
    fcr: u8,
    lcr: u8,
    mcr: u8,
    scr: u8,
    dll: u8,
    dlm: u8,
}

impl Default for Uart16550 {
    fn default() -> Self {
        Self::new()
    }
}

impl Uart16550 {
    pub fn new() -> Self {
        Self {
            tx_buffer: Vec::new(),
            rx_queue: VecDeque::new(),
            ier: 0,
            fcr: 0,
            lcr: 0x03, // 8N1
            mcr: 0,
            scr: 0,
            dll: 0x01, // 115200 baud divisor
            dlm: 0x00,
        }
    }

    /// Returns whether the Divisor Latch Access Bit (DLAB) is set.
    fn dlab(&self) -> bool {
        (self.lcr & 0x80) != 0
    }

    /// Queues host input bytes for the guest to read from `RBR`.
    pub fn push_input(&mut self, bytes: &[u8]) {
        self.rx_queue.extend(bytes);
    }

    /// Returns all bytes transmitted by the guest so far.
    pub fn output_bytes(&self) -> &[u8] {
        &self.tx_buffer
    }

    /// Returns transmitted bytes decoded lossily as UTF-8.
    pub fn output_string(&self) -> String {
        String::from_utf8_lossy(&self.tx_buffer).into_owned()
    }

    /// Reads an 8-bit register offset (`0..=7`).
    pub fn read(&mut self, offset: u16) -> u8 {
        match offset {
            0 => {
                if self.dlab() {
                    self.dll
                } else {
                    self.rx_queue.pop_front().unwrap_or(0)
                }
            }
            1 => {
                if self.dlab() {
                    self.dlm
                } else {
                    self.ier
                }
            }
            2 => {
                // IIR: report no pending interrupt (0x01) or THRE if enabled.
                if (self.ier & 0x02) != 0 {
                    0x02
                } else if !self.rx_queue.is_empty() && (self.ier & 0x01) != 0 {
                    0x04
                } else {
                    0x01
                }
            }
            3 => self.lcr,
            4 => self.mcr,
            5 => {
                // LSR: bit 5 (THRE) + bit 6 (TEMT) always ready; bit 0 = DR.
                let dr = if self.rx_queue.is_empty() { 0x00 } else { 0x01 };
                0x60 | dr
            }
            6 => 0xB0, // MSR: DCD + DSR + CTS asserted
            7 => self.scr,
            _ => 0xFF,
        }
    }

    /// Writes an 8-bit register offset (`0..=7`).
    pub fn write(&mut self, offset: u16, val: u8) {
        match offset {
            0 => {
                if self.dlab() {
                    self.dll = val;
                } else {
                    self.tx_buffer.push(val);
                }
            }
            1 => {
                if self.dlab() {
                    self.dlm = val;
                } else {
                    self.ier = val;
                }
            }
            2 => self.fcr = val,
            3 => self.lcr = val,
            4 => self.mcr = val,
            5 | 6 => {}
            7 => self.scr = val,
            _ => {}
        }
    }
}

/// Outcome returned when handling an x86 I/O port exit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IoExitAction {
    Continue,
    ResetRequested,
}

/// Minimal x86 I/O port bus routing legacy platform ports.
#[derive(Debug, Default)]
pub struct IoPortBus {
    pub serial: Uart16550,
    cmos_index: u8,
    pic1_mask: u8,
    pic2_mask: u8,
    pub last_post_code: u8,
    pub io_reads: u32,
    pub io_writes: u32,
}

impl IoPortBus {
    pub fn new() -> Self {
        Self {
            serial: Uart16550::new(),
            cmos_index: 0,
            pic1_mask: 0xFF,
            pic2_mask: 0xFF,
            last_post_code: 0,
            io_reads: 0,
            io_writes: 0,
        }
    }

    /// Handles an `IN` port access of width 1, 2, or 4 bytes.
    pub fn read(&mut self, port: u16, size: u8) -> u32 {
        self.io_reads = self.io_reads.saturating_add(1);
        let b = match port {
            COM1_BASE..=COM1_END => self.serial.read(port - COM1_BASE),
            PIC1_DATA => self.pic1_mask,
            PIC2_DATA => self.pic2_mask,
            CMOS_DATA_PORT => match self.cmos_index & 0x7F {
                0x0A => 0x26, // RTC register A (not updating)
                0x0B => 0x02, // 24-hour mode
                0x0D => 0x80, // RTC RAM valid
                _ => 0x00,
            },
            I8042_CMD_PORT => 0x00, // Input buffer empty, ready
            POST_PORT => self.last_post_code,
            _ => 0xFF,
        };
        match size {
            1 => u32::from(b),
            2 => u32::from(b) | (u32::from(b) << 8),
            _ => 0xFFFF_FFFF,
        }
    }

    /// Handles an `OUT` port access of width 1, 2, or 4 bytes.
    pub fn write(&mut self, port: u16, _size: u8, val: u32) -> IoExitAction {
        self.io_writes = self.io_writes.saturating_add(1);
        let byte = (val & 0xFF) as u8;
        match port {
            COM1_BASE..=COM1_END => self.serial.write(port - COM1_BASE, byte),
            PIC1_DATA => self.pic1_mask = byte,
            PIC2_DATA => self.pic2_mask = byte,
            PIC1_CMD | PIC2_CMD => {}
            CMOS_ADDR_PORT => self.cmos_index = byte,
            POST_PORT => self.last_post_code = byte,
            I8042_CMD_PORT if byte == 0xFE => return IoExitAction::ResetRequested,
            _ => {}
        }
        IoExitAction::Continue
    }
}

/// Virtio MMIO v2 register offsets (per Virtual I/O Device Spec v1.2).
pub const VIRTIO_MMIO_MAGIC: u32 = 0x7472_6976; // "virt"
pub const VIRTIO_MMIO_VERSION: u32 = 2;
pub const VIRTIO_VENDOR_ID: u32 = 0x554D_4551; // Standard test vendor tag

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VirtioDeviceId {
    Block = 2,
    Console = 3,
    Net = 1,
    Input = 18,
}

/// Minimal `virtio-mmio` v2 transport descriptor used by the VMM device bus.
#[derive(Debug, Clone)]
pub struct VirtioMmioDevice {
    pub base_addr: u64,
    pub device_id: VirtioDeviceId,
    pub irq: u8,
    pub status: u32,
    pub queue_sel: u32,
    pub device_features_sel: u32,
    pub driver_features_sel: u32,
    pub device_features: u64,
    pub driver_features: u64,
    pub interrupt_status: u32,
}

impl VirtioMmioDevice {
    pub fn new(base_addr: u64, device_id: VirtioDeviceId, irq: u8) -> Self {
        Self {
            base_addr,
            device_id,
            irq,
            status: 0,
            queue_sel: 0,
            device_features_sel: 0,
            driver_features_sel: 0,
            device_features: 1u64 << 32, // VIRTIO_F_VERSION_1
            driver_features: 0,
            interrupt_status: 0,
        }
    }

    pub fn read32(&self, offset: u64) -> u32 {
        match offset {
            0x000 => VIRTIO_MMIO_MAGIC,
            0x004 => VIRTIO_MMIO_VERSION,
            0x008 => self.device_id as u32,
            0x00C => VIRTIO_VENDOR_ID,
            0x010 => {
                if self.device_features_sel == 0 {
                    (self.device_features & 0xFFFF_FFFF) as u32
                } else {
                    (self.device_features >> 32) as u32
                }
            }
            0x034 => 256, // QueueNumMax
            0x044 => 0,   // QueueReady
            0x060 => self.interrupt_status,
            0x070 => self.status,
            0x0FC => 1, // ConfigGeneration
            _ => 0,
        }
    }

    pub fn write32(&mut self, offset: u64, val: u32) {
        match offset {
            0x014 => self.device_features_sel = val,
            0x020 => {
                if self.driver_features_sel == 0 {
                    self.driver_features =
                        (self.driver_features & 0xFFFF_FFFF_0000_0000) | u64::from(val);
                } else {
                    self.driver_features =
                        (self.driver_features & 0x0000_0000_FFFF_FFFF) | (u64::from(val) << 32);
                }
            }
            0x024 => self.driver_features_sel = val,
            0x030 => self.queue_sel = val,
            0x064 => self.interrupt_status &= !val,
            0x070 => self.status = val,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uart_16550_handles_dlab_lsr_and_tx_rx() {
        let mut u = Uart16550::new();
        assert_eq!(u.read(5) & 0x60, 0x60); // THRE | TEMT ready
        u.write(3, 0x80); // DLAB = 1
        u.write(0, 0x0C); // DLL = 12 (9600 baud)
        u.write(1, 0x00); // DLM = 0
        assert_eq!(u.read(0), 0x0C);
        u.write(3, 0x03); // DLAB = 0, 8N1
        u.write(0, b'O');
        u.write(0, b'K');
        assert_eq!(u.output_string(), "OK");
        u.push_input(b"hi");
        assert_eq!(u.read(5) & 0x01, 0x01); // DR
        assert_eq!(u.read(0), b'h');
        assert_eq!(u.read(0), b'i');
    }

    #[test]
    fn io_bus_routes_serial_and_reset() {
        let mut bus = IoPortBus::new();
        assert_eq!(bus.write(COM1_BASE, 1, u32::from(b'A')), IoExitAction::Continue);
        assert_eq!(bus.serial.output_string(), "A");
        assert_eq!(bus.write(POST_PORT, 1, 0x42), IoExitAction::Continue);
        assert_eq!(bus.last_post_code, 0x42);
        assert_eq!(bus.write(I8042_CMD_PORT, 1, 0xFE), IoExitAction::ResetRequested);
    }

    #[test]
    fn virtio_mmio_exposes_v2_magic_and_version() {
        let mut dev = VirtioMmioDevice::new(0xD000_0000, VirtioDeviceId::Block, 5);
        assert_eq!(dev.read32(0x000), VIRTIO_MMIO_MAGIC);
        assert_eq!(dev.read32(0x004), 2);
        assert_eq!(dev.read32(0x008), VirtioDeviceId::Block as u32);
        dev.write32(0x014, 1); // high feature word
        assert_eq!(dev.read32(0x010), 1); // VIRTIO_F_VERSION_1
        dev.write32(0x070, 0x0F);
        assert_eq!(dev.read32(0x070), 0x0F);
    }
}
