mod cli;
mod server;
mod win_gui;

use droidlet_core::adb;
use droidlet_core::apk;
use droidlet_core::bench;
use droidlet_core::bzimage;
use droidlet_core::config::{GpuMode, Preset};
use droidlet_core::doctor::run_doctor;
use droidlet_core::hypervisor;
use droidlet_core::image::inspect_image;
use droidlet_core::input::{list_saved_keymaps, KeymapProfile};
use droidlet_core::instance::{
    clone_instance, create_instance, list_instances, list_snapshots, load_instance,
    next_available_adb_port, remove_instance, restore_snapshot, save_snapshot, update_config_key,
};
use droidlet_core::media;
use droidlet_core::setup::{self, SetupOptions};
use droidlet_core::vmm;
use droidlet_core::{data_dir, format_bytes, Error};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::str::FromStr;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        cli::print_help();
        return ExitCode::SUCCESS;
    }

    let result = match args[0].as_str() {
        "doctor" => cmd_doctor(&args[1..]),
        "vm-selftest" => cmd_vm_selftest(&args[1..]),
        "vm-selftest64" => cmd_vm_selftest64(&args[1..]),
        "vm-boot" => cmd_vm_boot(&args[1..]),
        "setup" => cmd_setup(&args[1..]),
        "stop" => cmd_stop(&args[1..]),
        "bench" => cmd_bench(&args[1..]),
        "serve" => cmd_serve(&args[1..]),
        "create" => cmd_create(&args[1..]),
        "list" | "ls" => cmd_list(&args[1..]),
        "inspect" | "info" => cmd_inspect(&args[1..]),
        "config" => cmd_config(&args[1..]),
        "clone" => cmd_clone(&args[1..]),
        "snapshot" | "snap" => cmd_snapshot(&args[1..]),
        "remove" | "rm" | "delete" => cmd_remove(&args[1..]),
        "start" | "run" => cmd_start(&args[1..]),
        "avds" => cmd_avds(&args[1..]),
        "cameras" | "hardware" => cmd_cameras(&args[1..]),
        "emu" => cmd_emu(&args[1..]),
        "devices" => cmd_devices(&args[1..]),
        "apk" => cmd_apk(&args[1..]),
        "screencap" => cmd_screencap(&args[1..]),
        "forward" => cmd_forward(&args[1..]),
        "shell" => cmd_shell(&args[1..]),
        "logcat" => cmd_logcat(&args[1..]),
        "keymap" => cmd_keymap(&args[1..]),
        "gui" => win_gui::open_status_window().map_err(Error::InvalidInput),
        "version" | "-V" | "--version" => {
            println!("droidlet {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "help" | "-h" | "--help" => {
            cli::print_help();
            Ok(())
        }
        other => Err(Error::InvalidInput(format!(
            "unknown command '{other}' (run `droidlet help`)"
        ))),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn cmd_doctor(args: &[String]) -> droidlet_core::Result<()> {
    let json = args.iter().any(|a| a == "--json");
    let probe_vm = args.iter().any(|a| a == "--probe-vm");
    let report = run_doctor();

    if json {
        println!("{}", report.to_json());
        return Ok(());
    }

    println!("droidlet doctor (v{})", env!("CARGO_PKG_VERSION"));
    println!("  OS / Arch       : {} / {}", report.os, report.arch);
    println!("  CPU Threads     : {}", report.cpu_threads);
    match (report.avail_ram_mb, report.total_ram_mb) {
        (Some(avail), Some(total)) => {
            println!("  Memory          : {avail} MiB free / {total} MiB total");
        }
        _ => println!("  Memory          : unavailable"),
    }
    if let Some(free) = report.free_disk_mb {
        println!("  Free Disk       : {free} MiB (at {})", data_dir().display());
    }
    println!(
        "  Hypervisor      : {} [{}]",
        report.hypervisor.kind,
        if report.hypervisor.available {
            "READY"
        } else {
            "INACTIVE"
        }
    );
    println!("    Detail        : {}", report.hypervisor.detail);
    println!(
        "  Android SDK     : {}",
        report
            .sdk
            .sdk_root
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "not found".into())
    );
    println!(
        "    adb           : {}",
        report
            .sdk
            .adb
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "missing".into())
    );
    println!(
        "    emulator      : {}",
        report
            .sdk
            .emulator
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "not installed".into())
    );
    println!(
        "    qemu          : {}",
        report
            .sdk
            .qemu
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "not installed".into())
    );
    println!("    platforms     : {}", report.sdk.platforms.len());
    println!("    system-images : {}", report.sdk.system_images.len());
    println!(
        "  Recommended     : {} preset",
        report.recommended_preset.as_str()
    );

    if probe_vm {
        let vm = hypervisor::probe_partition();
        println!(
            "  VM Probe        : [{}] {}",
            if vm.success { "PASS" } else { "FAIL" },
            vm.detail
        );
    }

    if !report.notes.is_empty() {
        println!("\nNotes:");
        for n in &report.notes {
            println!("  - {n}");
        }
    }
    Ok(())
}

fn cmd_vm_selftest(args: &[String]) -> droidlet_core::Result<()> {
    let json = args.iter().any(|a| a == "--json");
    let res = vmm::run_serial_selftest()?;
    if json {
        println!("{}", res.to_json());
        return Ok(());
    }
    println!("VM self-test PASSED ({})", res.backend);
    println!("  Guest serial : {:?}", res.serial_output);
    println!(
        "  VM exits     : {} ({} IO reads, {} IO writes)",
        res.vm_exits, res.io_reads, res.io_writes
    );
    println!("  Elapsed      : {:.2} ms", res.elapsed_us as f64 / 1000.0);
    Ok(())
}

fn cmd_vm_selftest64(args: &[String]) -> droidlet_core::Result<()> {
    let json = args.iter().any(|a| a == "--json");
    let res = vmm::run_longmode_selftest()?;
    if json {
        println!("{}", res.to_json());
        return Ok(());
    }
    println!("64-bit Long-Mode self-test PASSED ({})", res.backend);
    println!("  Guest serial : {:?}", res.serial_output);
    println!(
        "  VM exits     : {} ({} IO reads, {} IO writes)",
        res.vm_exits, res.io_reads, res.io_writes
    );
    println!("  Elapsed      : {:.2} ms", res.elapsed_us as f64 / 1000.0);
    Ok(())
}

fn cmd_setup(args: &[String]) -> droidlet_core::Result<()> {
    let default_sdk = if cfg!(windows) && std::path::Path::new("D:\\").exists() {
        PathBuf::from(r"D:\Android\Sdk")
    } else if let Some(r) = adb::discover_sdk().sdk_root {
        r
    } else {
        data_dir().join("android-sdk")
    };
    let mut opts = SetupOptions {
        sdk_dir: default_sdk,
        api: 34,
        avd_name: "droidlet-lite".into(),
        ram_mb: 1024,
        gpu_mode: "swiftshader_indirect".into(),
        camera_back: "webcam0".into(),
        dry_run: false,
    };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--sdk-dir" => opts.sdk_dir = PathBuf::from(next_val(args, &mut i, "--sdk-dir")?),
            "--api" => {
                opts.api = next_val(args, &mut i, "--api")?
                    .parse()
                    .map_err(|_| Error::InvalidInput("invalid --api".into()))?;
            }
            "--avd" => opts.avd_name = next_val(args, &mut i, "--avd")?.to_string(),
            "--ram" => {
                opts.ram_mb = next_val(args, &mut i, "--ram")?
                    .parse()
                    .map_err(|_| Error::InvalidInput("invalid --ram".into()))?;
            }
            "--gpu" => opts.gpu_mode = next_val(args, &mut i, "--gpu")?.to_string(),
            "--dry-run" => opts.dry_run = true,
            flag => return Err(Error::InvalidInput(format!("unknown flag '{flag}'"))),
        }
        i += 1;
    }
    let summary = setup::run_setup(&opts)?;
    println!("{summary}");
    Ok(())
}

fn cmd_stop(args: &[String]) -> droidlet_core::Result<()> {
    let sdk = adb::discover_sdk();
    let console_port = if let Some(name) = args.first() {
        let inst = load_instance(name)?;
        if inst.config.adb_port % 2 == 1 {
            inst.config.adb_port.saturating_sub(1)
        } else {
            inst.config.adb_port
        }
    } else {
        5554
    };
    let out = adb::stop_emulator(&sdk, console_port)?;
    println!(
        "Stopped emulator-{console_port}{}",
        if out.is_empty() { String::new() } else { format!(" ({out})") }
    );
    Ok(())
}

fn cmd_vm_boot(args: &[String]) -> droidlet_core::Result<()> {
    let Some(kernel_path) = args.first() else {
        return Err(Error::InvalidInput(
            "usage: droidlet vm-boot <bzImage> [--initrd <path>] [--cmdline <str>] [--ram <MB>] [--inspect]"
                .into(),
        ));
    };
    let mut initrd: Option<PathBuf> = None;
    let mut cmdline = "console=ttyS0 earlyprintk=serial".to_string();
    let mut ram_mb: u32 = 512;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--initrd" => initrd = Some(PathBuf::from(next_val(args, &mut i, "--initrd")?)),
            "--cmdline" => cmdline = next_val(args, &mut i, "--cmdline")?.to_string(),
            "--ram" => {
                let v = next_val(args, &mut i, "--ram")?;
                ram_mb = v
                    .parse::<u32>()
                    .map_err(|_| Error::InvalidInput("invalid --ram".into()))?;
            }
            "--inspect" => {}
            flag => return Err(Error::InvalidInput(format!("unknown flag '{flag}'"))),
        }
        i += 1;
    }

    let raw = fs::read(kernel_path)?;
    let header = bzimage::parse_bzimage(&raw)?;
    let initrd_size = match &initrd {
        Some(p) => fs::metadata(p)?.len(),
        None => 0,
    };
    let plan = bzimage::plan_boot(header, ram_mb, &cmdline, initrd_size)?;
    let _zp = bzimage::build_zero_page(&raw, &plan)?;
    println!("bzImage validated & zero-page built:");
    println!("  {}", vmm::summarize_boot_plan(&plan));
    println!("  cmdline : {}", plan.cmdline);
    println!("  Note    : Direct 64-bit long-mode kernel execution via WHPX/KVM is wired next; use `droidlet start <name>` for QEMU/Android SDK emulator today.");
    Ok(())
}

fn cmd_create(args: &[String]) -> droidlet_core::Result<()> {
    let Some(name) = args.first() else {
        return Err(Error::InvalidInput(
            "usage: droidlet create <name> [options]".into(),
        ));
    };

    let mut preset = Preset::UltraLight;
    let mut ram_mb = None;
    let mut disk_mb = None;
    let mut cpus = None;
    let mut res = None;
    let mut dpi = None;
    let mut gpu = None;
    let mut api = None;
    let mut image = None;
    let mut headless = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--preset" => preset = Preset::from_str(next_val(args, &mut i, "--preset")?)?,
            "--ram" => {
                let v = next_val(args, &mut i, "--ram")?;
                ram_mb = Some(v.parse().map_err(|_| Error::InvalidInput("invalid --ram".into()))?);
            }
            "--disk" => {
                let v = next_val(args, &mut i, "--disk")?;
                disk_mb = Some(v.parse().map_err(|_| Error::InvalidInput("invalid --disk".into()))?);
            }
            "--cpus" => {
                let v = next_val(args, &mut i, "--cpus")?;
                cpus = Some(v.parse().map_err(|_| Error::InvalidInput("invalid --cpus".into()))?);
            }
            "--res" => {
                let v = next_val(args, &mut i, "--res")?;
                res = Some(cli::parse_resolution(v).map_err(Error::InvalidInput)?);
            }
            "--dpi" => {
                let v = next_val(args, &mut i, "--dpi")?;
                dpi = Some(v.parse().map_err(|_| Error::InvalidInput("invalid --dpi".into()))?);
            }
            "--gpu" => gpu = Some(GpuMode::from_str(next_val(args, &mut i, "--gpu")?)?),
            "--api" => {
                let v = next_val(args, &mut i, "--api")?;
                api = Some(v.parse().map_err(|_| Error::InvalidInput("invalid --api".into()))?);
            }
            "--image" => image = Some(PathBuf::from(next_val(args, &mut i, "--image")?)),
            "--headless" => headless = true,
            flag => return Err(Error::InvalidInput(format!("unknown flag '{flag}'"))),
        }
        i += 1;
    }

    let port = next_available_adb_port();
    let inst = create_instance(name, preset, |c| {
        c.adb_port = port;
        if let Some(v) = ram_mb { c.ram_mb = v; }
        if let Some(v) = disk_mb { c.disk_mb = v; }
        if let Some(v) = cpus { c.cpus = v; }
        if let Some((w, h)) = res { c.width = w; c.height = h; }
        if let Some(v) = dpi { c.dpi = v; }
        if let Some(v) = gpu { c.gpu = v; }
        if let Some(v) = api { c.android_api = v; }
        if let Some(v) = image { c.base_image = Some(v); }
        c.headless = headless;
    })?;

    println!("Created instance '{}'", inst.config.name);
    println!("  Directory  : {}", inst.dir.display());
    println!(
        "  Resources  : {} MiB RAM, {} vCPU, {}x{} @ {} dpi",
        inst.config.ram_mb, inst.config.cpus, inst.config.width, inst.config.height, inst.config.dpi
    );
    println!("  ADB Port   : {}", inst.config.adb_port);
    if let Some(info) = &inst.disk_info {
        println!(
            "  Sparse Disk: {} allocated / {} virtual",
            format_bytes(info.allocated_bytes),
            format_bytes(info.virtual_bytes)
        );
    }
    Ok(())
}

fn cmd_list(args: &[String]) -> droidlet_core::Result<()> {
    let json = args.iter().any(|a| a == "--json");
    let items = list_instances()?;
    if json {
        let rows: Vec<String> = items
            .iter()
            .map(|inst| {
                let (used, virt) = inst
                    .disk_info
                    .as_ref()
                    .map(|d| (d.allocated_bytes, d.virtual_bytes))
                    .unwrap_or((0, 0));
                format!(
                    "{{\"name\":\"{}\",\"preset\":\"{}\",\"ram_mb\":{},\"cpus\":{},\"allocated_bytes\":{},\"virtual_bytes\":{},\"adb_port\":{}}}",
                    inst.config.name,
                    inst.config.preset.as_str(),
                    inst.config.ram_mb,
                    inst.config.cpus,
                    used,
                    virt,
                    inst.config.adb_port
                )
            })
            .collect();
        println!("[{}]", rows.join(","));
        return Ok(());
    }

    if items.is_empty() {
        println!("No instances found in {}", data_dir().join("instances").display());
        println!("Tip: create one with `droidlet create dev --preset ultra-light`");
        return Ok(());
    }
    println!(
        "{:<16} {:<12} {:>7} {:>5} {:>10} {:>10} {:>6}",
        "NAME", "PRESET", "RAM", "CPU", "USED", "VIRTUAL", "PORT"
    );
    for inst in items {
        let (used, virt) = inst
            .disk_info
            .as_ref()
            .map(|d| (format_bytes(d.allocated_bytes), format_bytes(d.virtual_bytes)))
            .unwrap_or_else(|| ("-".into(), "-".into()));
        println!(
            "{:<16} {:<12} {:>5}MB {:>5} {:>10} {:>10} {:>6}",
            inst.config.name,
            inst.config.preset.as_str(),
            inst.config.ram_mb,
            inst.config.cpus,
            used,
            virt,
            inst.config.adb_port
        );
    }
    Ok(())
}

fn cmd_inspect(args: &[String]) -> droidlet_core::Result<()> {
    let Some(name) = args.first() else {
        return Err(Error::InvalidInput("usage: droidlet inspect <name>".into()));
    };
    let inst = load_instance(name)?;
    println!("Instance: {} ({})", inst.config.name, inst.dir.display());
    print!("{}", inst.config.to_toml());
    if let Some(info) = &inst.disk_info {
        println!(
            "userdata_disk = {} ({} allocated / {} virtual)",
            info.format.as_str(),
            format_bytes(info.allocated_bytes),
            format_bytes(info.virtual_bytes)
        );
    }
    if let Some(base) = &inst.config.base_image {
        match inspect_image(base) {
            Ok(info) => println!(
                "base_image_info = {} ({} allocated / {} virtual)",
                info.format.as_str(),
                format_bytes(info.allocated_bytes),
                format_bytes(info.virtual_bytes)
            ),
            Err(e) => println!("base_image_info = error ({e})"),
        }
    }
    Ok(())
}

fn cmd_config(args: &[String]) -> droidlet_core::Result<()> {
    if args.len() != 3 {
        return Err(Error::InvalidInput(
            "usage: droidlet config <name> <key> <value>".into(),
        ));
    }
    let updated = update_config_key(&args[0], &args[1], &args[2])?;
    println!("Updated '{}' ({} = {})", updated.name, args[1], args[2]);
    Ok(())
}

fn cmd_clone(args: &[String]) -> droidlet_core::Result<()> {
    if args.len() != 2 {
        return Err(Error::InvalidInput("usage: droidlet clone <src> <dst>".into()));
    }
    let cloned = clone_instance(&args[0], &args[1])?;
    println!(
        "Cloned '{}' -> '{}' ({} MiB RAM, port {}, fresh sparse disk)",
        args[0], cloned.config.name, cloned.config.ram_mb, cloned.config.adb_port
    );
    Ok(())
}

fn cmd_snapshot(args: &[String]) -> droidlet_core::Result<()> {
    let sub = args.first().map(String::as_str).unwrap_or("");
    match sub {
        "save" => {
            if args.len() != 3 {
                return Err(Error::InvalidInput(
                    "usage: droidlet snapshot save <instance> <tag>".into(),
                ));
            }
            let snap = save_snapshot(&args[1], &args[2])?;
            println!(
                "Saved snapshot '{}' for '{}' ({} bytes)",
                snap.tag, args[1], snap.config_bytes
            );
            Ok(())
        }
        "list" => {
            if args.len() < 2 {
                return Err(Error::InvalidInput(
                    "usage: droidlet snapshot list <instance> [--json]".into(),
                ));
            }
            let json = args.iter().any(|a| a == "--json");
            let snaps = list_snapshots(&args[1])?;
            if json {
                let rows: Vec<String> = snaps
                    .iter()
                    .map(|s| {
                        format!(
                            "{{\"tag\":\"{}\",\"created_unix_secs\":{},\"config_bytes\":{}}}",
                            s.tag, s.created_unix_secs, s.config_bytes
                        )
                    })
                    .collect();
                println!("[{}]", rows.join(","));
                return Ok(());
            }
            if snaps.is_empty() {
                println!("No snapshots for '{}'.", args[1]);
                return Ok(());
            }
            for s in snaps {
                println!("{:<20} {:>6} B  unix:{}", s.tag, s.config_bytes, s.created_unix_secs);
            }
            Ok(())
        }
        "restore" => {
            if args.len() != 3 {
                return Err(Error::InvalidInput(
                    "usage: droidlet snapshot restore <instance> <tag>".into(),
                ));
            }
            let cfg = restore_snapshot(&args[1], &args[2])?;
            println!(
                "Restored '{}' from snapshot '{}' ({} MiB RAM, {} vCPU)",
                cfg.name, args[2], cfg.ram_mb, cfg.cpus
            );
            Ok(())
        }
        _ => Err(Error::InvalidInput(
            "usage: droidlet snapshot <save|list|restore> ...".into(),
        )),
    }
}

fn cmd_remove(args: &[String]) -> droidlet_core::Result<()> {
    let Some(name) = args.first() else {
        return Err(Error::InvalidInput("usage: droidlet remove <name>".into()));
    };
    let removed = remove_instance(name)?;
    println!("Removed instance '{name}' ({})", removed.display());
    Ok(())
}

fn cmd_start(args: &[String]) -> droidlet_core::Result<()> {
    let Some(name) = args.first() else {
        return Err(Error::InvalidInput(
            "usage: droidlet start <name> [--avd <avd_name>] [--dry-run]".into(),
        ));
    };
    let mut avd = None;
    let mut dry_run = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--avd" => avd = Some(next_val(args, &mut i, "--avd")?.to_string()),
            "--dry-run" => dry_run = true,
            flag => return Err(Error::InvalidInput(format!("unknown flag '{flag}'"))),
        }
        i += 1;
    }

    let inst = load_instance(name)?;
    let sdk = adb::discover_sdk();
    let hv = hypervisor::probe();

    // Backend 1: Android SDK emulator — auto-selects explicit --avd, matching name, or first AVD!
    let chosen_avd = avd
        .clone()
        .or_else(|| sdk.avds.iter().find(|a| a.eq_ignore_ascii_case(&inst.config.name)).cloned())
        .or_else(|| sdk.avds.first().cloned());

    if let (Some(emulator_bin), Some(avd_name)) = (&sdk.emulator, &chosen_avd) {
        let cmd_args = adb::build_emulator_args(&inst.config, avd_name);
        println!("Launching Android AVD '{avd_name}' (camera_back={}, camera_front={}, audio={}):",
            inst.config.camera_back, inst.config.camera_front, inst.config.audio);
        println!("  {} {}", emulator_bin.display(), cmd_args.join(" "));
        if dry_run {
            return Ok(());
        }
        let pid = adb::start_avd_detached(&sdk, &inst.config, avd_name)?;
        println!("Started Android Emulator window (PID {pid}) on adb port {}.", inst.config.adb_port);
        return Ok(());
    }

    if let (Some(qemu_bin), Some(base_img)) = (&sdk.qemu, &inst.config.base_image) {
        let cmd_args = adb::build_qemu_args(&inst.config, base_img, hv.available);
        println!("Launch command: {} {}", qemu_bin.display(), cmd_args.join(" "));
        if dry_run {
            return Ok(());
        }
        let status = Command::new(qemu_bin).args(&cmd_args).status()?;
        if !status.success() {
            return Err(Error::Hypervisor(format!("qemu exited with {status}")));
        }
        return Ok(());
    }

    let hw = media::discover_hardware();
    println!(
        "Instance '{}' is ready ({} MiB RAM, {} vCPU, camera_back={}, audio={}),",
        inst.config.name, inst.config.ram_mb, inst.config.cpus, inst.config.camera_back, inst.config.audio
    );
    println!("but NO Android emulator / AVD is installed yet to open an Android window.");
    println!("  Hypervisor : {} [{}]", hv.kind, if hv.available { "READY" } else { "INACTIVE" });
    println!("  Webcams    : {}", hw.cameras.len());
    println!("  AVDs found : {}", sdk.avds.len());
    println!("  Emulator   : {}", if sdk.emulator.is_some() { "installed" } else { "NOT installed" });
    println!("\nInstall the lightweight Android emulator + AOSP image (on D: if C: is full):");
    println!("  sdkmanager --sdk_root=D:\\Android\\Sdk \"emulator\" \"system-images;android-34;default;x86_64\"");
    println!("  avdmanager create avd -n droidlet-lite -k \"system-images;android-34;default;x86_64\" --device pixel_4");
    Ok(())
}

fn cmd_avds(args: &[String]) -> droidlet_core::Result<()> {
    let json = args.iter().any(|a| a == "--json");
    let sdk = adb::discover_sdk();
    if json {
        let list = sdk
            .avds
            .iter()
            .map(|a| format!("\"{a}\""))
            .collect::<Vec<_>>()
            .join(",");
        println!(
            "{{\"emulator_installed\":{},\"sdk_root\":{},\"avds\":[{list}]}}",
            sdk.emulator.is_some(),
            sdk.sdk_root
                .as_ref()
                .map(|p| format!("\"{}\"", p.to_string_lossy().replace('\\', "\\\\")))
                .unwrap_or_else(|| "null".into())
        );
        return Ok(());
    }
    println!(
        "Emulator : {}",
        sdk.emulator
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "not installed".into())
    );
    if sdk.avds.is_empty() {
        println!("AVDs     : none found");
    } else {
        println!("AVDs ({}):", sdk.avds.len());
        for a in &sdk.avds {
            println!("  - {a}");
        }
    }
    Ok(())
}

fn cmd_cameras(args: &[String]) -> droidlet_core::Result<()> {
    let json = args.iter().any(|a| a == "--json");
    let hw = media::discover_hardware();
    if json {
        println!("{}", hw.to_json());
        return Ok(());
    }
    println!("PC Webcams ({}):", hw.cameras.len());
    if hw.cameras.is_empty() {
        println!("  (none detected — use camera_back=emulated or virtualscene)");
    } else {
        for c in &hw.cameras {
            println!("  {:<10} {} [{}]", c.id, c.name, c.status);
        }
    }
    println!("Audio / Mic ({}):", hw.audio.len());
    for a in &hw.audio {
        println!("  {:<10} {} [{}]", a.id, a.name, a.status);
    }
    Ok(())
}

fn cmd_emu(args: &[String]) -> droidlet_core::Result<()> {
    let (serial, rest) = split_serial(args);
    let Some(cmd) = rest.first().map(String::as_str) else {
        return Err(Error::InvalidInput(
            "usage: droidlet emu [-s <serial>] <rotate|gps <lat> <lon>|battery <0-100>|network <speed>|kill>"
                .into(),
        ));
    };
    let sdk = adb::discover_sdk();
    let out = match cmd {
        "rotate" => adb::emu_control(&sdk, serial, &["rotate"])?,
        "kill" => adb::emu_control(&sdk, serial, &["kill"])?,
        "gps" => {
            if rest.len() < 3 {
                return Err(Error::InvalidInput("usage: droidlet emu gps <lat> <lon>".into()));
            }
            // Note: Android `emu geo fix` takes <longitude> <latitude>.
            adb::emu_control(&sdk, serial, &["geo", "fix", &rest[2], &rest[1]])?
        }
        "battery" => {
            let level = rest
                .get(1)
                .ok_or_else(|| Error::InvalidInput("usage: droidlet emu battery <0-100>".into()))?;
            adb::emu_control(&sdk, serial, &["power", "capacity", level])?
        }
        "network" => {
            let speed = rest
                .get(1)
                .ok_or_else(|| Error::InvalidInput("usage: droidlet emu network <speed>".into()))?;
            adb::emu_control(&sdk, serial, &["network", "speed", speed])?
        }
        other => {
            return Err(Error::InvalidInput(format!("unknown emu command '{other}'")));
        }
    };
    println!("{}", if out.is_empty() { "OK" } else { &out });
    Ok(())
}

fn cmd_devices(args: &[String]) -> droidlet_core::Result<()> {
    let json = args.iter().any(|a| a == "--json");
    let sdk = adb::discover_sdk();
    let devices = adb::list_devices(&sdk)?;
    if json {
        let rows: Vec<String> = devices
            .iter()
            .map(|d| {
                format!(
                    "{{\"serial\":\"{}\",\"state\":\"{}\",\"details\":\"{}\"}}",
                    d.serial, d.state, d.details
                )
            })
            .collect();
        println!("[{}]", rows.join(","));
        return Ok(());
    }
    if devices.is_empty() {
        println!("No Android devices connected.");
        return Ok(());
    }
    for d in devices {
        println!("{:<22} {:<10} {}", d.serial, d.state, d.details);
    }
    Ok(())
}

fn cmd_bench(args: &[String]) -> droidlet_core::Result<()> {
    let json = args.iter().any(|a| a == "--json");
    let mut iters = 5usize;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--iters" {
            let v = next_val(args, &mut i, "--iters")?;
            iters = v
                .parse::<usize>()
                .map_err(|_| Error::InvalidInput("invalid --iters".into()))?;
        }
        i += 1;
    }
    let r = bench::run_bench(iters)?;
    if json {
        println!("{}", r.to_json());
        return Ok(());
    }
    println!("droidlet benchmark (v{})", env!("CARGO_PKG_VERSION"));
    println!(
        "  Sparse 1 GiB disk : {} allocated in {:.2} ms",
        format_bytes(r.sparse_disk_allocated_bytes),
        r.sparse_disk_create_us as f64 / 1000.0
    );
    if r.vm_ok {
        println!(
            "  {} guest boot     : min {:.2} ms | median {:.2} ms | max {:.2} ms ({} runs)",
            r.vm_backend,
            r.vm_min_us as f64 / 1000.0,
            r.vm_median_us as f64 / 1000.0,
            r.vm_max_us as f64 / 1000.0,
            r.iterations
        );
    } else {
        println!("  VM boot bench     : skipped (hypervisor unavailable/entitlement missing)");
    }
    Ok(())
}

fn cmd_serve(args: &[String]) -> droidlet_core::Result<()> {
    let mut bind = "127.0.0.1".to_string();
    let mut port: u16 = 7788;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--bind" => bind = next_val(args, &mut i, "--bind")?.to_string(),
            "--port" => {
                let v = next_val(args, &mut i, "--port")?;
                port = v
                    .parse::<u16>()
                    .map_err(|_| Error::InvalidInput("invalid --port".into()))?;
            }
            flag => return Err(Error::InvalidInput(format!("unknown flag '{flag}'"))),
        }
        i += 1;
    }
    server::serve(&bind, port)
}

fn cmd_apk(args: &[String]) -> droidlet_core::Result<()> {
    match args.first().map(String::as_str) {
        Some("install") => {
            let Some(apk_path) = args.get(1) else {
                return Err(Error::InvalidInput("missing APK file path".into()));
            };
            let mut serial = None;
            if args.get(2).map(String::as_str) == Some("-s") {
                serial = args.get(3).map(String::as_str);
            }
            let sdk = adb::discover_sdk();
            let out = adb::install_apk(&sdk, serial, &PathBuf::from(apk_path))?;
            println!("{out}");
            Ok(())
        }
        Some("inspect") => {
            let Some(apk_path) = args.get(1) else {
                return Err(Error::InvalidInput(
                    "usage: droidlet apk inspect <path.apk> [--json]".into(),
                ));
            };
            let json = args.iter().any(|a| a == "--json");
            let report = apk::inspect_apk_file(&PathBuf::from(apk_path))?;
            if json {
                println!("{}", report.to_json());
                return Ok(());
            }
            println!("APK Inspection: {apk_path}");
            println!(
                "  Size          : {} compressed / {} uncompressed ({} entries)",
                format_bytes(report.file_size),
                format_bytes(report.uncompressed_bytes),
                report.entry_count
            );
            println!(
                "  Manifest/Res  : AndroidManifest.xml={} | resources.arsc={}",
                report.has_manifest, report.has_resources
            );
            println!("  DEX files     : {}", report.dex_count);
            println!(
                "  Native ABIs   : {}",
                if report.abis.is_empty() {
                    "none (pure Java/Kotlin)".into()
                } else {
                    report.abis.join(", ")
                }
            );
            println!("  Compatibility : {}", report.compatibility);
            Ok(())
        }
        _ => Err(Error::InvalidInput(
            "usage: droidlet apk <install|inspect> <path.apk> ...".into(),
        )),
    }
}

fn cmd_screencap(args: &[String]) -> droidlet_core::Result<()> {
    let Some(out_path) = args.first() else {
        return Err(Error::InvalidInput(
            "usage: droidlet screencap <out.png> [-s <serial>]".into(),
        ));
    };
    let mut serial = None;
    if args.get(1).map(String::as_str) == Some("-s") {
        serial = args.get(2).map(String::as_str);
    }
    let sdk = adb::discover_sdk();
    let bytes = adb::screencap(&sdk, serial, &PathBuf::from(out_path))?;
    println!("Saved screenshot to {out_path} ({})", format_bytes(bytes));
    Ok(())
}

fn cmd_forward(args: &[String]) -> droidlet_core::Result<()> {
    if args.len() < 2 {
        return Err(Error::InvalidInput(
            "usage: droidlet forward <local_port> <remote_port> [-s <serial>]".into(),
        ));
    }
    let local: u16 = args[0]
        .parse()
        .map_err(|_| Error::InvalidInput("invalid local port".into()))?;
    let remote: u16 = args[1]
        .parse()
        .map_err(|_| Error::InvalidInput("invalid remote port".into()))?;
    let serial = if args.get(2).map(String::as_str) == Some("-s") {
        args.get(3).map(String::as_str)
    } else {
        None
    };
    let sdk = adb::discover_sdk();
    adb::forward_port(&sdk, serial, local, remote)?;
    println!("Forwarded tcp:{local} -> tcp:{remote}");
    Ok(())
}

fn cmd_shell(args: &[String]) -> droidlet_core::Result<()> {
    let (serial, rest) = split_serial(args);
    let sdk = adb::discover_sdk();
    let code = adb::run_shell(&sdk, serial, rest)?;
    if code != 0 {
        return Err(Error::Adb(format!("shell exited with code {code}")));
    }
    Ok(())
}

fn cmd_logcat(args: &[String]) -> droidlet_core::Result<()> {
    let (serial, rest) = split_serial(args);
    let sdk = adb::discover_sdk();
    let code = adb::run_logcat(&sdk, serial, rest)?;
    if code != 0 {
        return Err(Error::Adb(format!("logcat exited with code {code}")));
    }
    Ok(())
}

fn cmd_keymap(args: &[String]) -> droidlet_core::Result<()> {
    match args.first().map(String::as_str) {
        Some("init") => {
            let profile = match args.get(1).map(String::as_str).unwrap_or("dev") {
                "dev" | "default" => KeymapProfile::default_dev(),
                "wasd" | "game" => KeymapProfile::default_wasd(),
                other => {
                    return Err(Error::InvalidInput(format!(
                        "unknown keymap template '{other}' (expected: dev, wasd)"
                    )));
                }
            };
            let path = profile.save()?;
            println!("Saved keymap '{}' to {}", profile.name, path.display());
            Ok(())
        }
        Some("list") => {
            let list = list_saved_keymaps();
            if list.is_empty() {
                println!("No saved keymaps yet. Run `droidlet keymap init dev` or `wasd`.");
            } else {
                for name in list {
                    println!("{name}");
                }
            }
            Ok(())
        }
        Some("send") => {
            if args.len() < 3 {
                return Err(Error::InvalidInput(
                    "usage: droidlet keymap send <dev|wasd> <key> [--size WxH] [-s <serial>]"
                        .into(),
                ));
            }
            let profile = match args[1].as_str() {
                "dev" | "dev-default" => KeymapProfile::default_dev(),
                "wasd" | "wasd-lite" => KeymapProfile::default_wasd(),
                other => {
                    return Err(Error::InvalidInput(format!(
                        "unknown keymap '{other}' (expected: dev, wasd)"
                    )));
                }
            };
            let key = &args[2];
            let mut size = (720u32, 1280u32);
            let mut serial = None;
            let mut i = 3;
            while i < args.len() {
                match args[i].as_str() {
                    "--size" => {
                        size = cli::parse_resolution(next_val(args, &mut i, "--size")?)
                            .map_err(Error::InvalidInput)?;
                    }
                    "-s" => serial = Some(next_val(args, &mut i, "-s")?.to_string()),
                    flag => return Err(Error::InvalidInput(format!("unknown flag '{flag}'"))),
                }
                i += 1;
            }
            let input_args = profile.to_adb_input_args(key, size.0, size.1)?;
            let sdk = adb::discover_sdk();
            adb::send_input_args(&sdk, serial.as_deref(), &input_args)?;
            println!("Sent '{}' -> adb shell {}", key, input_args.join(" "));
            Ok(())
        }
        _ => Err(Error::InvalidInput(
            "usage: droidlet keymap <init|list|send> ...".into(),
        )),
    }
}

fn split_serial(args: &[String]) -> (Option<&str>, &[String]) {
    if args.first().map(String::as_str) == Some("-s") && args.len() >= 2 {
        (Some(args[1].as_str()), &args[2..])
    } else {
        (None, args)
    }
}

fn next_val<'a>(args: &'a [String], i: &mut usize, flag: &str) -> droidlet_core::Result<&'a str> {
    *i += 1;
    args.get(*i)
        .map(String::as_str)
        .ok_or_else(|| Error::InvalidInput(format!("flag '{flag}' requires a value")))
}
