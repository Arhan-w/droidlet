# droidlet

**Ultra-lightweight, zero-bloat Android emulator runner and dev toolkit written in pure Rust.**

Inspired by the tiny native footprint philosophy of tools like TailRemote — built for developers and testers who want fast startup, minimal RAM overhead, sparse storage usage, and zero Electron/CEF/adware bloat.

> **Status (`v0.1.0`):** Honest, working, publish-ready foundation. Today `droidlet` ships a **zero-dependency pure Rust** binary (**`465 KiB`** release build), a **working WHPX micro-VMM** that boots a real x86 guest in **~42 ms** and streams output over virtual COM1 (`0x3F8`), OS-sparse virtual overlay disks, an Android SDK/`adb` dev toolkit, keymap profiles, an Apple-HIG-inspired **native Win32 desktop UI** (`droidlet gui`), and a standalone **web UI preview** (`ui/index.html`). Full Android OS kernel (`bzImage`/PVH) + EROFS `system.img` booting is the next milestone (`v0.2.0`).

---

## Why droidlet?

| | Heavy Desktop Emulators | `droidlet` |
|---|---|---|
| Host binary & UI | 300 MB–1 GB+ (Qt/CEF/Electron + launchers) | **< 1 MB** native Rust binary (zero external crates) |
| Idle host RAM | Hundreds of MB before Android boots | **~2–10 MB** |
| Virtual disks | Multi-GB eager allocations | **OS-sparse files** (`FSCTL_SET_SPARSE` on NTFS / hole-backed on Unix) |
| Low-RAM hosts (4 GB) | Struggles / swaps heavily | First-class `ultra-light` preset (`512 MiB`, `1 vCPU`, no boot anim) |

---

## Quick Start

### 1. Build from source

Requires Rust `1.75+`. No external crates or C toolchains required.

```bash
cargo build --release
```

### 2. Run host diagnostics

```bash
droidlet doctor
droidlet doctor --probe-vm   # live WHPX/KVM partition create/setup/delete check
droidlet vm-selftest         # boots a real x86 guest in WHPX via COM1 (0x3F8)
droidlet doctor --json       # machine-readable output for CI
```

Verified output on Windows 11 (Intel Core i5-3210M, 4 GB RAM, WHPX):

```text
VM self-test PASSED (WHPX)
  Guest serial : "Hi from WHPX!"
  VM exits     : 14 (13 COM1 writes)
  Elapsed      : 42.22 ms
```

### 3. Create a lightweight sparse instance

```bash
droidlet create dev --preset ultra-light
droidlet list
droidlet inspect dev
```

On NTFS, a `1 GiB` sparse `userdata.img` occupies **near-zero physical bytes** until Android actually writes to it.

### 4. Dev & testing commands

```bash
droidlet devices                         # list connected adb devices
droidlet apk install app-debug.apk       # install/reinstall APK via adb
droidlet shell getprop ro.build.version.release
droidlet logcat *:E
droidlet keymap init wasd                # generate a starter keymap JSON
droidlet gui                             # open the native Win32 status window
```

### 5. Launch a guest (v0.1 backends)

```bash
droidlet start dev --avd <your_avd_name> --dry-run
```

If `emulator` (Android SDK) or `qemu-system-x86_64` (with `--image <path>`) is installed, `droidlet` launches it with stripped, low-RAM flags (`-no-boot-anim`, `-no-snapshot-save`, `-no-audio`, `-netdelay none`, `-netspeed full`).

---

## Architecture

```
droidlet/
├── crates/droidlet-core/    # Zero-dependency library
│   ├── config.rs            # Presets (ultra-light, dev, balanced) + TOML-lite config
│   ├── hypervisor.rs        # Dynamic WinHvPlatform.dll (WHPX) & /dev/kvm probes
│   ├── vmm.rs               # Pure-Rust WHPX micro-VMM (GPA mapping, vCPU, COM1 exits)
│   ├── image.rs             # Sparse disks + magic header checks (ANDROID!, EROFS, ext4, qcow2)
│   ├── instance.rs          # Multi-instance manager with shared-base-image layout
│   ├── adb.rs               # Android SDK discovery, adb wrappers, lean launch arg builder
│   ├── doctor.rs            # Live CPU/RAM/disk/hypervisor/SDK report & preset advisor
│   └── input.rs             # Virtual multi-touch keymap profile model & JSON writer
└── crates/droidlet/         # Thin CLI + native Win32 status window
    ├── main.rs
    ├── cli.rs
    └── win_gui.rs
```

---

## UI (Apple HIG–inspired)

Both the native Win32 app (`droidlet gui`) and the standalone single-file web preview ([`ui/index.html`](ui/index.html)) follow the design tokens and rules from [`dickwu/apple-design-skill`](https://github.com/dickwu/apple-design-skill):

- Automatic system Light/Dark mode (DWM dark title bar on Windows; `prefers-color-scheme` on web).
- Sidebar + inset grouped cards, verb-first Title Case buttons, paired icon+text status pills.
- Liquid Glass restricted to the compact floating bottom tab bar on web (never on content cards).
- All 14 Light & Dark text/surface pairs verified at **≥ 4.5:1 WCAG contrast**.

## Repository & Releases

- Repository: `https://github.com/Arhan-w/droidlet`
- Tagged releases (`v*`) trigger `.github/workflows/release.yml`, which runs tests and publishes stripped Windows & Linux archives.

---

## Roadmap

- **v0.1.0** *(current)* — Zero-dep core, WHPX/KVM probe & partition smoke test, OS-sparse overlay disks, instance manager, lean emulator/QEMU launch planner, `adb` dev toolkit, keymap JSON, HIG-styled native Win32 desktop UI (`droidlet gui`) + standalone web preview (`ui/index.html`), CI release pipeline.
- **v0.2.0** — Built-in Rust VMM runner (WHPX on Windows / KVM on Linux) booting a minimal AOSP x86_64 kernel + read-only EROFS `system.img` directly with `virtio-blk`, `virtio-net`, and `virtio-input`.
- **v0.3.0** — Direct GPU-accelerated framebuffer (`gfxstream` / DX12 / Vulkan) + live keymapping overlay + instant snapshots.
- **v0.4.0** — Optional microG profile, multi-instance shared memory, and optional ultra-low-latency browser streaming (TailRemote-style).

---

## License

MIT — see [LICENSE-MIT](LICENSE-MIT).
