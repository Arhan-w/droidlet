//! Zero-dependency APK inspector reading ZIP central directory headers directly.
//!
//! Reports native ABIs (`arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86`), DEX count,
//! manifest/resources presence, total uncompressed install footprint, and an
//! immediate compatibility verdict for x86_64 emulators vs. ARM64 devices.

use crate::{json_escape, Error, Result};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

const EOCD_SIG: u32 = 0x0605_4B50;
const CD_SIG: u32 = 0x0201_4B50;

/// Summary extracted from an Android `.apk` (ZIP) archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApkReport {
    pub file_size: u64,
    pub entry_count: u32,
    pub uncompressed_bytes: u64,
    pub dex_count: u32,
    pub has_manifest: bool,
    pub has_resources: bool,
    pub abis: Vec<String>,
    pub compatibility: &'static str,
}

impl ApkReport {
    pub fn to_json(&self) -> String {
        let abis = self
            .abis
            .iter()
            .map(|a| format!("\"{}\"", json_escape(a)))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{\"file_size\":{},\"entry_count\":{},\"uncompressed_bytes\":{},\"dex_count\":{},\"has_manifest\":{},\"has_resources\":{},\"abis\":[{}],\"compatibility\":\"{}\"}}",
            self.file_size,
            self.entry_count,
            self.uncompressed_bytes,
            self.dex_count,
            self.has_manifest,
            self.has_resources,
            abis,
            self.compatibility
        )
    }
}

/// Inspects an `.apk` file on disk.
pub fn inspect_apk_file(path: &Path) -> Result<ApkReport> {
    let data = fs::read(path)?;
    inspect_apk_bytes(&data)
}

/// Parses a ZIP-formatted APK from raw bytes without external crates.
pub fn inspect_apk_bytes(data: &[u8]) -> Result<ApkReport> {
    if data.len() < 22 {
        return Err(Error::InvalidInput("file too small to be a valid APK/ZIP".into()));
    }
    // Locate End of Central Directory (scan up to 64 KiB + 22 bytes from end).
    let search_start = data.len().saturating_sub(22 + 65_535);
    let mut eocd_off = None;
    let mut pos = data.len() - 22;
    loop {
        if read_u32(data, pos) == EOCD_SIG {
            eocd_off = Some(pos);
            break;
        }
        if pos == search_start {
            break;
        }
        pos -= 1;
    }
    let eocd = eocd_off.ok_or_else(|| Error::InvalidInput("missing ZIP EOCD record".into()))?;
    let total_entries = u32::from(read_u16(data, eocd + 10));
    let cd_size = read_u32(data, eocd + 12) as usize;
    let cd_offset = read_u32(data, eocd + 16) as usize;

    if cd_offset.saturating_add(cd_size) > data.len() {
        return Err(Error::InvalidInput(
            "APK central directory extends beyond end of file".into(),
        ));
    }

    let mut cursor = cd_offset;
    let cd_end = cd_offset + cd_size;
    let mut parsed_entries = 0u32;
    let mut uncompressed_bytes = 0u64;
    let mut dex_count = 0u32;
    let mut has_manifest = false;
    let mut has_resources = false;
    let mut abis = BTreeSet::new();

    while cursor + 46 <= cd_end && parsed_entries < total_entries {
        if read_u32(data, cursor) != CD_SIG {
            break;
        }
        let uncomp_size = u64::from(read_u32(data, cursor + 24));
        let name_len = read_u16(data, cursor + 28) as usize;
        let extra_len = read_u16(data, cursor + 30) as usize;
        let comment_len = read_u16(data, cursor + 32) as usize;

        let name_start = cursor + 46;
        let name_end = name_start + name_len;
        if name_end > cd_end {
            break;
        }
        let name = String::from_utf8_lossy(&data[name_start..name_end]);
        uncompressed_bytes = uncompressed_bytes.saturating_add(uncomp_size);
        parsed_entries += 1;

        if name == "AndroidManifest.xml" {
            has_manifest = true;
        } else if name == "resources.arsc" {
            has_resources = true;
        } else if name.starts_with("classes") && name.ends_with(".dex") && !name.contains('/') {
            dex_count += 1;
        } else if let Some(rest) = name.strip_prefix("lib/") {
            if let Some((abi, file)) = rest.split_once('/') {
                if file.ends_with(".so") && !abi.is_empty() {
                    abis.insert(abi.to_string());
                }
            }
        }

        cursor = name_end + extra_len + comment_len;
    }

    let compatibility = if abis.is_empty() {
        "pure-java-kotlin"
    } else if abis.contains("x86_64") {
        "native-x86_64"
    } else if abis.contains("x86") {
        "native-x86"
    } else {
        "arm-only"
    };

    Ok(ApkReport {
        file_size: data.len() as u64,
        entry_count: parsed_entries,
        uncompressed_bytes,
        dex_count,
        has_manifest,
        has_resources,
        abis: abis.into_iter().collect(),
        compatibility,
    })
}

fn read_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}
fn read_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_minimal_zip(entries: &[(&str, u32)]) -> Vec<u8> {
        let mut cd = Vec::new();
        for (name, uncomp_size) in entries {
            let mut h = vec![0u8; 46];
            h[0..4].copy_from_slice(&CD_SIG.to_le_bytes());
            h[24..28].copy_from_slice(&uncomp_size.to_le_bytes());
            h[28..30].copy_from_slice(&(name.len() as u16).to_le_bytes());
            cd.extend_from_slice(&h);
            cd.extend_from_slice(name.as_bytes());
        }
        let mut eocd = vec![0u8; 22];
        eocd[0..4].copy_from_slice(&EOCD_SIG.to_le_bytes());
        eocd[8..10].copy_from_slice(&(entries.len() as u16).to_le_bytes());
        eocd[10..12].copy_from_slice(&(entries.len() as u16).to_le_bytes());
        eocd[12..16].copy_from_slice(&(cd.len() as u32).to_le_bytes());
        eocd[16..20].copy_from_slice(&0u32.to_le_bytes());

        let mut zip = cd;
        zip.extend_from_slice(&eocd);
        zip
    }

    #[test]
    fn detects_arm_only_and_x86_64_apks() {
        let arm_zip = build_minimal_zip(&[
            ("AndroidManifest.xml", 1200),
            ("resources.arsc", 4000),
            ("classes.dex", 90000),
            ("classes2.dex", 45000),
            ("lib/arm64-v8a/libapp.so", 500000),
        ]);
        let arm = inspect_apk_bytes(&arm_zip).unwrap();
        assert!(arm.has_manifest);
        assert!(arm.has_resources);
        assert_eq!(arm.dex_count, 2);
        assert_eq!(arm.abis, vec!["arm64-v8a"]);
        assert_eq!(arm.compatibility, "arm-only");

        let x86_zip = build_minimal_zip(&[
            ("AndroidManifest.xml", 1000),
            ("classes.dex", 50000),
            ("lib/arm64-v8a/libapp.so", 400000),
            ("lib/x86_64/libapp.so", 420000),
        ]);
        let x86 = inspect_apk_bytes(&x86_zip).unwrap();
        assert_eq!(x86.compatibility, "native-x86_64");
        assert_eq!(x86.abis, vec!["arm64-v8a", "x86_64"]);
    }
}
