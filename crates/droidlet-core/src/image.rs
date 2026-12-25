//! Sparse virtual disk creation and Android image header inspection.
//!
//! Using OS-level sparse files (`FSCTL_SET_SPARSE` on NTFS, hole-backed
//! `set_len` on Linux/macOS) means a 2 GiB userdata overlay occupies near-zero
//! physical bytes on disk until Android actually writes blocks to it.

use crate::Result;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Detected container/filesystem format of a disk or Android image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    AndroidBoot,
    Erofs,
    Ext4,
    Qcow2,
    RawOrEmpty,
}

impl ImageFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            ImageFormat::AndroidBoot => "android-bootimg",
            ImageFormat::Erofs => "erofs",
            ImageFormat::Ext4 => "ext4",
            ImageFormat::Qcow2 => "qcow2",
            ImageFormat::RawOrEmpty => "raw",
        }
    }
}

/// Summary of an image file's virtual vs. physical (allocated) disk usage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageInfo {
    pub format: ImageFormat,
    pub virtual_bytes: u64,
    pub allocated_bytes: u64,
}

/// Creates a sparse raw disk image of `size_mb` MiB at `path`.
///
/// On Windows NTFS this marks the file with `FSCTL_SET_SPARSE` so unwritten
/// regions consume zero physical clusters.
pub fn create_sparse_disk(path: &Path, size_mb: u32) -> Result<ImageInfo> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)?;

    #[cfg(windows)]
    {
        // Best-effort: mark NTFS file sparse before extending its logical size.
        // Non-NTFS volumes (e.g. FAT32) simply ignore the ioctl.
        let _ = mark_file_sparse_windows(&file);
    }

    let virtual_bytes = u64::from(size_mb) * 1024 * 1024;
    file.set_len(virtual_bytes)?;
    drop(file);

    inspect_image(path)
}

/// Inspects an image's magic bytes, logical size, and actual allocated bytes on disk.
pub fn inspect_image(path: &Path) -> Result<ImageInfo> {
    let mut file = File::open(path)?;
    let meta = file.metadata()?;
    let virtual_bytes = meta.len();
    let format = detect_format(&mut file, virtual_bytes)?;
    let allocated_bytes = physical_size_bytes(path, &meta);

    Ok(ImageInfo {
        format,
        virtual_bytes,
        allocated_bytes,
    })
}

fn detect_format(file: &mut File, len: u64) -> Result<ImageFormat> {
    let mut head = [0u8; 8];
    if len >= 8 {
        file.seek(SeekFrom::Start(0))?;
        file.read_exact(&mut head)?;
        if &head == b"ANDROID!" {
            return Ok(ImageFormat::AndroidBoot);
        }
        if &head[0..4] == b"QFI\xfb" {
            return Ok(ImageFormat::Qcow2);
        }
    }

    // EROFS superblock starts at offset 1024 with LE magic 0xE0F5E1E2.
    if len >= 1028 {
        let mut magic = [0u8; 4];
        file.seek(SeekFrom::Start(1024))?;
        file.read_exact(&mut magic)?;
        if u32::from_le_bytes(magic) == 0xE0F5_E1E2 {
            return Ok(ImageFormat::Erofs);
        }
    }

    // ext2/3/4 superblock magic 0xEF53 sits at offset 1024 + 0x38 = 1080.
    if len >= 1082 {
        let mut magic = [0u8; 2];
        file.seek(SeekFrom::Start(1080))?;
        file.read_exact(&mut magic)?;
        if u16::from_le_bytes(magic) == 0xEF53 {
            return Ok(ImageFormat::Ext4);
        }
    }

    Ok(ImageFormat::RawOrEmpty)
}

#[cfg(windows)]
fn mark_file_sparse_windows(file: &File) -> bool {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use std::ptr;

    const FSCTL_SET_SPARSE: u32 = 0x0009_00C4;

    extern "system" {
        fn DeviceIoControl(
            h_device: *mut c_void,
            dw_io_control_code: u32,
            lp_in_buffer: *const c_void,
            n_in_buffer_size: u32,
            lp_out_buffer: *mut c_void,
            n_out_buffer_size: u32,
            lp_bytes_returned: *mut u32,
            lp_overlapped: *mut c_void,
        ) -> i32;
    }

    let mut returned: u32 = 0;
    // SAFETY: valid file handle from Rust File; no input/output buffers needed.
    let ok = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            FSCTL_SET_SPARSE,
            ptr::null(),
            0,
            ptr::null_mut(),
            0,
            &mut returned,
            ptr::null_mut(),
        )
    };
    ok != 0
}

#[cfg(windows)]
fn physical_size_bytes(path: &Path, meta: &fs::Metadata) -> u64 {
    use std::os::windows::ffi::OsStrExt;

    extern "system" {
        fn GetCompressedFileSizeW(lp_file_name: *const u16, lp_file_size_high: *mut u32) -> u32;
        fn GetLastError() -> u32;
    }

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut high: u32 = 0;
    // SAFETY: null-terminated UTF-16 path string.
    let low = unsafe { GetCompressedFileSizeW(wide.as_ptr(), &mut high) };
    if low == u32::MAX {
        // Check whether it's an error vs. a legitimate 0xFFFFFFFF low DWORD.
        let err = unsafe { GetLastError() };
        if err != 0 {
            return meta.len();
        }
    }
    (u64::from(high) << 32) | u64::from(low)
}

#[cfg(unix)]
fn physical_size_bytes(_path: &Path, meta: &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    // st_blocks is always measured in 512-byte units on POSIX.
    meta.blocks().saturating_mul(512)
}

#[cfg(not(any(windows, unix)))]
fn physical_size_bytes(_path: &Path, meta: &fs::Metadata) -> u64 {
    meta.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_path(name: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("droidlet_img_test_{name}_{nanos}.img"))
    }

    #[test]
    fn creates_sparse_disk_and_detects_raw() {
        let p = temp_path("sparse");
        let info = create_sparse_disk(&p, 64).expect("sparse creation failed");
        assert_eq!(info.format, ImageFormat::RawOrEmpty);
        assert_eq!(info.virtual_bytes, 64 * 1024 * 1024);
        assert!(
            info.allocated_bytes < info.virtual_bytes,
            "expected sparse allocated bytes ({}) < virtual ({})",
            info.allocated_bytes,
            info.virtual_bytes
        );
        let _ = fs::remove_file(p);
    }

    #[test]
    fn detects_erofs_and_android_boot_headers() {
        let p_boot = temp_path("boot");
        let mut f = File::create(&p_boot).unwrap();
        f.write_all(b"ANDROID!extra_header").unwrap();
        drop(f);
        assert_eq!(inspect_image(&p_boot).unwrap().format, ImageFormat::AndroidBoot);
        let _ = fs::remove_file(p_boot);

        let p_erofs = temp_path("erofs");
        let mut f = File::create(&p_erofs).unwrap();
        f.seek(SeekFrom::Start(1024)).unwrap();
        f.write_all(&0xE0F5_E1E2u32.to_le_bytes()).unwrap();
        drop(f);
        assert_eq!(inspect_image(&p_erofs).unwrap().format, ImageFormat::Erofs);
        let _ = fs::remove_file(p_erofs);
    }
}
