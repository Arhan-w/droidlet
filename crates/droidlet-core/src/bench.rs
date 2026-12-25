//! Reproducible performance benchmark measuring hypervisor boot latency and
//! OS-sparse virtual disk creation/inspection speed.

use crate::image::create_sparse_disk;
use crate::vmm;
use crate::{json_escape, Result};
use std::fs;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Summary statistics from a benchmark run.
#[derive(Debug, Clone)]
pub struct BenchReport {
    pub iterations: usize,
    pub vm_backend: String,
    pub vm_ok: bool,
    pub vm_min_us: u64,
    pub vm_median_us: u64,
    pub vm_max_us: u64,
    pub sparse_disk_create_us: u64,
    pub sparse_disk_allocated_bytes: u64,
    pub sparse_disk_virtual_bytes: u64,
}

impl BenchReport {
    pub fn to_json(&self) -> String {
        format!(
            "{{\"iterations\":{},\"vm_backend\":\"{}\",\"vm_ok\":{},\"vm_min_us\":{},\"vm_median_us\":{},\"vm_max_us\":{},\"sparse_disk_create_us\":{},\"sparse_disk_allocated_bytes\":{},\"sparse_disk_virtual_bytes\":{}}}",
            self.iterations,
            json_escape(&self.vm_backend),
            self.vm_ok,
            self.vm_min_us,
            self.vm_median_us,
            self.vm_max_us,
            self.sparse_disk_create_us,
            self.sparse_disk_allocated_bytes,
            self.sparse_disk_virtual_bytes
        )
    }
}

/// Runs `iterations` cycles of the live hypervisor self-test plus a 1 GiB
/// sparse disk create/inspect/cleanup benchmark.
pub fn run_bench(iterations: usize) -> Result<BenchReport> {
    let iters = iterations.clamp(1, 50);

    // 1) Sparse 1 GiB disk create + inspect benchmark
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = std::env::temp_dir().join(format!("droidlet_bench_{nanos}.img"));
    let t_disk = Instant::now();
    let disk_info = create_sparse_disk(&tmp, 1024)?;
    let sparse_disk_create_us = t_disk.elapsed().as_micros() as u64;
    let _ = fs::remove_file(&tmp);

    // 2) Hypervisor guest boot latency benchmark (best-effort if runner lacks entitlement/HW)
    let mut samples = Vec::with_capacity(iters);
    let mut backend = "none".to_string();
    let mut vm_ok = true;
    for _ in 0..iters {
        match vmm::run_serial_selftest() {
            Ok(res) => {
                backend = res.backend.to_string();
                samples.push(res.elapsed_us);
            }
            Err(_) => {
                vm_ok = false;
                break;
            }
        }
    }
    samples.sort_unstable();
    let (vm_min_us, vm_median_us, vm_max_us) = if samples.is_empty() {
        (0, 0, 0)
    } else {
        (
            samples[0],
            samples[samples.len() / 2],
            samples[samples.len() - 1],
        )
    };

    Ok(BenchReport {
        iterations: samples.len(),
        vm_backend: backend,
        vm_ok,
        vm_min_us,
        vm_median_us,
        vm_max_us,
        sparse_disk_create_us,
        sparse_disk_allocated_bytes: disk_info.allocated_bytes,
        sparse_disk_virtual_bytes: disk_info.virtual_bytes,
    })
}
