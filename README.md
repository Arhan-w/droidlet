<div align="center">

<img src="docs/assets/hero-banner.png" alt="droidlet — Ultra-light Android emulator runner and WHPX micro-VMM written in pure Rust" width="100%" />

<p>
  <strong>Tiny. Native. Zero bloat.</strong><br />
  An open-source Android emulator runner, dev toolkit, and pure-Rust WHPX micro-VMM — built for developers and testers who refuse to sacrifice gigabytes of RAM and disk space just to run light Android apps.
</p>

<p>
  <a href="https://github.com/Arhan-w/droidlet/releases/latest"><img src="https://img.shields.io/github/v/release/Arhan-w/droidlet?color=0974df&style=flat-square&label=release" alt="Latest release" /></a>
  <a href="https://github.com/Arhan-w/droidlet/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/Arhan-w/droidlet/release.yml?branch=main&style=flat-square&label=CI" alt="CI status" /></a>
  <img src="https://img.shields.io/badge/binary-465%20KiB-30d158?style=flat-square" alt="Binary size 465 KiB" />
  <img src="https://img.shields.io/badge/dependencies-0%20crates-ff9f0a?style=flat-square" alt="Zero external crates" />
  <img src="https://img.shields.io/badge/WHPX%20boot-12.04%20ms-0a84ff?style=flat-square" alt="WHPX boot 12.04 ms" />
  <a href="LICENSE-MIT"><img src="https://img.shields.io/github/license/Arhan-w/droidlet?style=flat-square" alt="MIT License" /></a>
</p>

<p>
  <a href="#-demo">Demo</a> ·
  <a href="#-ui-showcase">UI Showcase</a> ·
  <a href="#-quick-start">Quick Start</a> ·
  <a href="#-commands">Commands</a> ·
  <a href="#-architecture">Architecture</a> ·
  <a href="#-roadmap">Roadmap</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

</div>

---

## ⚡ Why droidlet?

Inspired by the ultra-tiny native footprint philosophy of tools like **TailRemote**, `droidlet` strips away Electron, Qt, CEF, ad launchers, and eager multi-gigabyte disk images.

| | Typical Desktop Emulators | `droidlet` (`v0.1.0`) |
| --- | --- | --- |
| **Host binary & UI** | 300 MB – 1 GB+ (Qt / Electron / CEF) | **`465 KiB`** single native `.exe` (**`244 KiB`** zipped) |
| **External Rust crates** | Hundreds | **`0`** (pure `std` + dynamic OS APIs) |
| **Idle host memory** | Hundreds of MB before Android boots | **~2–10 MB** |
| **Virtual disk overhead** | Multi-GB eager allocation | **OS-sparse files** (`0 B` allocated on NTFS until written) |
| **Low-RAM hosts (4 GB)** | Struggles & swaps heavily | First-class `ultra-light` preset (`512 MiB`, `1 vCPU`, no boot anim) |
| **Built-in VMM core** | Heavy VirtualBox / QEMU forks | Pure-Rust **WHPX micro-VMM** (`12.04 ms` verified guest boot) |

> **Honest `v0.1.0` scope:** Today `droidlet` ships the complete zero-dependency engine, working WHPX micro-VMM (`vm-selftest` booting a real x86 guest over virtual COM1), OS-sparse disks, `adb` dev toolkit, lean launcher flags for Android SDK `emulator` / `qemu-system-x86_64`, and the Apple HIG–inspired UI. Direct booting of a full AOSP x86_64 Linux kernel (`bzImage` / PVH) + EROFS `system.img` is the **`v0.2.0`** milestone.

---

## 🎬 Demo

<div align="center">
  <img src="docs/assets/demo.gif" alt="droidlet animated demo showing WHPX boot, sparse disk creation, and footprint comparison" width="820" />
  <br />
  <sub>
    Prefer crisp H.264 video? <a href="docs/assets/demo.mp4"><strong>Watch / Download demo.mp4 (94 KiB)</strong></a>
  </sub>
</div>

### Verified real-hardware WHPX boot

Measured directly on **Windows 11 Pro · Intel Core i5-3210M · 3,995 MiB RAM**:

```text
> droidlet.exe vm-selftest
VM self-test PASSED (WHPX)
  Guest serial : "Hi from WHPX!"
  VM exits     : 14 (13 COM1 writes)
  Elapsed      : 12.04 ms
```

---

## 🎨 UI Showcase

Both the **native Win32 app** (`droidlet gui`, zero Electron/CEF/Qt) and the **standalone single-file web preview** ([`ui/index.html`](ui/index.html)) follow the design tokens and rules from [`dickwu/apple-design-skill`](https://github.com/dickwu/apple-design-skill):

- Follows the **OS Light/Dark mode** automatically (DWM dark title bar on Windows; `prefers-color-scheme` on web — no manual theme switch).
- **Inset grouped cards**, verb-first Title Case buttons, paired dot + text status pills (never color-only).
- **Liquid Glass** restricted strictly to the compact bottom tab bar on narrow viewports (never on content cards).
- Respects `prefers-reduced-motion`, `prefers-reduced-transparency`, and `prefers-contrast: more`.
- **14 / 14** Light & Dark text/surface pairs verified at **≥ 4.5:1 WCAG contrast**.

<table>
  <tr>
    <th width="50%">Light Mode (Desktop)</th>
    <th width="50%">Dark Mode (Desktop)</th>
  </tr>
  <tr>
    <td><img src="docs/assets/ui-preview-light.png" alt="droidlet Light Mode UI" /></td>
    <td><img src="docs/assets/ui-preview-dark.png" alt="droidlet Dark Mode UI" /></td>
  </tr>
</table>

<div align="center">
  <img src="docs/assets/ui-preview-mobile.png" alt="droidlet compact responsive view with floating Liquid Glass bottom tab bar" width="320" />
  <br />
  <sub>Compact responsive layout featuring a floating Liquid Glass tab bar (controls layer only)</sub>
</div>

---

## 🚀 Quick Start

### Option A — Download the release binary

Grab **`droidlet-windows-x86_64.zip`** (244 KiB) or **`droidlet-linux-x86_64.tar.gz`** from [**Releases**](https://github.com/Arhan-w/droidlet/releases/latest), unzip, and run:

```bash
droidlet doctor --probe-vm
droidlet vm-selftest
droidlet gui
```

### Option B — Build from source

Requires **Rust 1.75+** — zero external crates, zero C toolchain required.

```bash
git clone https://github.com/Arhan-w/droidlet.git
cd droidlet
cargo test --workspace
cargo build --release --bin droidlet
```

The stripped LTO binary lands at `target/release/droidlet.exe` (`465 KiB` on Windows).

---

## 🧰 Commands

| Command | Description |
| --- | --- |
| `droidlet doctor [--json] [--probe-vm]` | Report OS, CPU, RAM, free disk, WHPX/KVM status, Android SDK & recommended preset |
| `droidlet vm-selftest` | Boot a real 16-bit x86 guest in WHPX and stream COM1 (`0x3F8`) serial output |
| `droidlet create <name> [options]` | Create a sparse instance (`--preset`, `--ram`, `--disk`, `--cpus`, `--res`, `--dpi`, `--gpu`, `--image`, `--headless`) |
| `droidlet list` | List all instances with physical **allocated** vs. **virtual** disk size |
| `droidlet inspect <name>` | Inspect instance config and image magic headers (`ANDROID!`, EROFS, ext4, qcow2) |
| `droidlet remove <name>` | Delete an instance and its sparse overlay disk |
| `droidlet start <name> [--avd <name>] [--dry-run]` | Launch via stripped low-RAM `emulator` or `qemu-system-x86_64` flags |
| `droidlet devices` | List connected `adb` devices |
| `droidlet apk install <path> [-s <serial>]` | Install or reinstall an APK via `adb` |
| `droidlet shell [-s <serial>] <args...>` | Run an `adb shell` command |
| `droidlet logcat [-s <serial>] [filters...]` | Stream `adb logcat` |
| `droidlet keymap init [dev\|wasd]` | Generate a starter virtual multi-touch keymap JSON profile |
| `droidlet gui` | Open the native Win32 Apple HIG–inspired desktop UI |

---

## 🏗 Architecture

```mermaid
flowchart LR
    CLI["droidlet CLI\n(cli.rs / main.rs)"] --> CORE["droidlet-core\n(zero external crates)"]
    GUI["Native Win32 GUI\n(win_gui.rs · HIG tokens)"] --> CORE
    CORE --> VMM["WHPX Micro-VMM\n(vmm.rs · GPA + COM1 exits)"]
    CORE --> HV["Hypervisor Probe\n(hypervisor.rs · WHPX / KVM)"]
    CORE --> IMG["Sparse Disks & Headers\n(image.rs · NTFS sparse / EROFS)"]
    CORE --> INST["Instance Manager\n(instance.rs · presets & TOML)"]
    CORE --> ADB["Android SDK & ADB\n(adb.rs · devices / apk / launch)"]
    CORE --> INP["Keymap Profiles\n(input.rs · multi-touch JSON)"]
```

```text
droidlet/
├── crates/
│   ├── droidlet-core/          # Pure-Rust zero-dependency core library
│   │   └── src/
│   │       ├── vmm.rs          # WHPX micro-VMM (VirtualAlloc, WHvMapGpaRange, vCPU, COM1)
│   │       ├── hypervisor.rs   # Dynamic WinHvPlatform.dll & Linux /dev/kvm probes
│   │       ├── image.rs        # OS-sparse disks & magic detection (ANDROID!, EROFS, ext4, qcow2)
│   │       ├── instance.rs     # Multi-instance manager with sparse overlay layout
│   │       ├── config.rs       # Presets (ultra-light, dev, balanced) & TOML-lite codec
│   │       ├── doctor.rs       # Live host RAM/disk/CPU/SDK diagnostics + JSON export
│   │       ├── adb.rs          # Android SDK discovery, adb helpers, lean launch flags
│   │       └── input.rs        # Virtual touch keymap model & JSON serializer
│   └── droidlet/               # Thin CLI + native Win32 HIG desktop app
│       └── src/
│           ├── main.rs         # Command dispatch
│           ├── cli.rs          # Help & argument parsing
│           └── win_gui.rs      # Double-buffered DPI-aware Win32 UI (Light/Dark + DWM)
├── ui/index.html               # Single-file interactive Apple HIG web preview
├── docs/assets/                # Hero banner, demo GIF/MP4, UI screenshots
└── .github/                    # CI/Release workflow, issue & PR templates
```

---

## 🗺 Roadmap

- **v0.1.0** *(shipped)* — Zero-dependency pure Rust core, working WHPX micro-VMM (`12.04 ms` guest boot), OS-sparse disks, `adb` dev toolkit, lean launcher flags, native Win32 HIG UI + web preview, CI release pipeline, full OSS templates.
- **v0.2.0** — 64-bit Linux kernel (`bzImage` / PVH) loader on top of `vmm.rs` + Linux `/dev/kvm` parity + minimal `virtio-blk` / `virtio-net` / `virtio-input` + read-only EROFS `system.img` boot.
- **v0.3.0** — Hardware-accelerated display pipeline (`gfxstream` / DX12 / Vulkan) + live keymapping overlay + instant VM snapshots.
- **v0.4.0** — Optional microG profile, copy-on-write multi-instance sharing, and optional ultra-low-latency browser streaming (TailRemote-style).

---

## 🤝 Contributing & Community

Contributions are very welcome — especially if you love **Rust systems programming**, **WHPX/KVM virtualization**, **virtio devices**, or **lean UI engineering**.

- Read [CONTRIBUTING.md](CONTRIBUTING.md) to get started.
- Report bugs or propose features via [GitHub Issues](https://github.com/Arhan-w/droidlet/issues).
- Follow our [Code of Conduct](CODE_OF_CONDUCT.md) and [Security Policy](SECURITY.md).

## License

Released under the [MIT License](LICENSE-MIT). Copyright © 2026 Arhan.

<div align="center">
  <sub>If you want a genuinely lightweight Android emulator built in pure Rust, consider starring the repository ⭐</sub>
</div>
