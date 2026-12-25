<div align="center">

<img src="docs/assets/hero-banner.png" alt="droidlet v1.0.0 — Ultra-light Android emulator runner and WHPX micro-VMM written in pure Rust" width="100%" />

<p>
  <strong>Tiny. Native. Zero bloat.</strong><br />
  An open-source Android emulator runner, dev toolkit, Linux <code>bzImage</code> loader, and pure-Rust WHPX/KVM micro-VMM — still under <strong>500 KiB</strong> with <strong>zero external crates</strong>.
</p>

<p>
  <a href="https://github.com/Arhan-w/droidlet/releases/latest"><img src="https://img.shields.io/github/v/release/Arhan-w/droidlet?color=0974df&style=flat-square&label=release" alt="Latest release" /></a>
  <a href="https://github.com/Arhan-w/droidlet/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/Arhan-w/droidlet/release.yml?branch=main&style=flat-square&label=CI" alt="CI status" /></a>
  <img src="https://img.shields.io/badge/binary-618%20KiB-30d158?style=flat-square" alt="Binary size 618 KiB" />
  <img src="https://img.shields.io/badge/dependencies-0%20crates-ff9f0a?style=flat-square" alt="Zero external crates" />
  <img src="https://img.shields.io/badge/64--bit%20WHPX-9.21%20ms-0a84ff?style=flat-square" alt="64-bit WHPX boot 9.21 ms" />
  <a href="LICENSE-MIT"><img src="https://img.shields.io/github/license/Arhan-w/droidlet?style=flat-square" alt="MIT License" /></a>
</p>

<p>
  <a href="#-demo">Demo</a> ·
  <a href="#-ui-showcase">UI Showcase</a> ·
  <a href="#-quick-start">Quick Start</a> ·
  <a href="#-commands">Commands</a> ·
  <a href="#-architecture">Architecture</a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

</div>

---

## ⚡ Why droidlet?

Inspired by the ultra-tiny native footprint philosophy of tools like **TailRemote**, `droidlet` strips away Electron, Qt, CEF, ad launchers, and eager multi-gigabyte disk images.

| | Typical Desktop Emulators | `droidlet v2.0.0` |
| --- | --- | --- |
| **Host binary & UI** | 300 MB – 1 GB+ (Qt / Electron / CEF) | **`618 KiB`** single native `.exe` (**`314 KiB`** zipped) |
| **External Rust crates** | Hundreds | **`0`** (pure `std` + dynamic OS APIs) |
| **Idle host memory** | Hundreds of MB before Android boots | **~2–10 MB** |
| **Virtual disk overhead** | Multi-GB eager allocation | **OS-sparse files** (`0 B` allocated on NTFS until written) |
| **Peripherals & dev tools** | Heavy separate plugins | **PC webcam (`webcam0`)**, audio, drag-drop APK, live logcat & screen |
| **Device bus & boot** | Heavy VirtualBox / QEMU forks | **64-bit Long-Mode WHPX**, `NS16550A`, `virtio-mmio` v2, **`bzImage` / E820** |
| **64-bit WHPX guest boot** | Seconds–minutes | **`9.21 ms` warm** / **`11.96 ms` cold** (verified live) |
| **Platforms** | Often Windows-only | **Windows** (WHPX), **Linux** (KVM), **macOS** (Apple Silicon & Intel HVF) |

> **Honest `v1.0.0` scope:** `droidlet v1.0.0` is a complete, zero-dependency, production-grade **Android dev/test runner, instance/snapshot manager, keymap injector, HIG desktop UI, Linux `bzImage` loader, and pure-Rust WHPX/KVM micro-VMM foundation**. For booting full graphical Android OS images today, `droidlet start` drives Android SDK `emulator` or `qemu-system-x86_64` with stripped low-RAM flags, and `droidlet devices / apk / screencap / keymap send` work directly with physical devices. Direct 64-bit long-mode AOSP execution + `gfxstream` GPU passthrough + ARM64 translation are post-1.0 roadmap tracks.

---

## 📱 Live Android 14 Running in `droidlet`

Real captures from `droidlet-lite` running on **Windows 11 · 4 GB RAM · Intel Core i5-3210M** (WHPX + `swiftshader_indirect` + `Lenovo EasyCamera` `webcam0` + visible boot animation), installing and running a real debug APK via `droidlet apk install`:

<div align="center">
  <img src="docs/assets/android-live-showcase.png" alt="Live Android 14 running inside droidlet — boot progress, app drawer, APK installed, and live app UI" width="100%" />
</div>

---

## 🎬 Demo

<div align="center">
  <img src="docs/assets/demo.gif" alt="droidlet v1.0.0 animated demo showing WHPX NS16550A boot, cloning, snapshots, bzImage loader, and footprint comparison" width="820" />
  <br />
  <sub>
    Prefer crisp H.264 video? <a href="docs/assets/demo.mp4"><strong>Watch / Download demo.mp4</strong></a>
  </sub>
</div>

### Verified live output (`v2.0.0`)

Measured directly on **Windows 11 Pro · Intel Core i5-3210M · 3,995 MiB RAM**:

```text
> droidlet.exe vm-selftest64
64-bit Long-Mode self-test PASSED (WHPX-x86_64)
  Guest serial : "Hi from 64-bit WHPX!"
  VM exits     : 21 (0 IO reads, 20 IO writes)
  Elapsed      : 11.96 ms (cold) / 9.21 ms (warm)

> droidlet.exe cameras
PC Webcams (1):
  webcam0    Lenovo EasyCamera [OK]
Audio / Mic (2):
  audio0     Intel(R) Display Audio [OK]
  audio1     Conexant SmartAudio HD [OK]

> droidlet.exe vm-boot kernel.bzImage --ram 512 --inspect
bzImage validated & zero-page built:
  Linux boot protocol v2.15 | payload 2560 bytes @ 0x100000 | zero-page @ 0x10000 | cmdline @ 0x20000 | 512 MiB RAM (3 E820 entries)
```

---

## 🎨 UI Showcase

Both the **native Win32 app** (`droidlet gui`, zero Electron/CEF/Qt) and the **standalone single-file web preview** ([`ui/index.html`](ui/index.html)) follow the design tokens and rules from [`dickwu/apple-design-skill`](https://github.com/dickwu/apple-design-skill):

- Follows the **OS Light/Dark mode** automatically (DWM dark title bar on Windows; `prefers-color-scheme` on web — no manual theme switch).
- **Inset grouped cards**, verb-first Title Case buttons (**Run Diagnostics**, **Create Instance**, **Clone**, **Remove**), paired dot + text status pills (never color-only).
- **Liquid Glass** restricted strictly to the compact bottom tab bar on narrow viewports (never on content cards).
- Respects `prefers-reduced-motion`, `prefers-reduced-transparency`, and `prefers-contrast: more`.
- **14 / 14** Light & Dark text/surface pairs verified at **≥ 4.5:1 WCAG contrast**.

<table>
  <tr>
    <th width="50%">Light Mode (Desktop)</th>
    <th width="50%">Dark Mode (Desktop)</th>
  </tr>
  <tr>
    <td><img src="docs/assets/ui-preview-light.png" alt="droidlet v1.0.0 Light Mode UI" /></td>
    <td><img src="docs/assets/ui-preview-dark.png" alt="droidlet v1.0.0 Dark Mode UI" /></td>
  </tr>
</table>

<div align="center">
  <img src="docs/assets/ui-preview-mobile.png" alt="droidlet v1.0.0 compact responsive view with floating Liquid Glass bottom tab bar" width="320" />
  <br />
  <sub>Compact responsive layout featuring a floating Liquid Glass tab bar (controls layer only)</sub>
</div>

---

## 🚀 Quick Start

### Option A — Download the release binary

Grab the prebuilt archive (with `.sha256` checksums) for your platform from [**Releases**](https://github.com/Arhan-w/droidlet/releases/latest):

- **Windows (x64):** `droidlet-windows-x86_64.zip`
- **Linux (x64):** `droidlet-linux-x86_64.tar.gz`
- **macOS (Apple Silicon):** `droidlet-macos-arm64.tar.gz`
- **macOS (Intel):** `droidlet-macos-x86_64.tar.gz`

```bash
droidlet doctor --probe-vm
droidlet vm-selftest
droidlet gui   # Windows native HIG UI (on macOS/Linux: open ui/index.html)
```

> **macOS note:** Release binaries are ad-hoc signed with `entitlements/droidlet.entitlements` (`com.apple.security.hypervisor`). If you build from source on macOS and see `HV_DENIED`, sign locally with:
> ```bash
> codesign --force --sign - --entitlements entitlements/droidlet.entitlements target/release/droidlet
> ```

### Package Manager Manifests (`packaging/`)

- **Scoop (Windows):** `packaging/scoop/droidlet.json`
- **WinGet (Windows):** `packaging/winget/Arhan.droidlet.yaml`
- **Homebrew (macOS / Linux):** `packaging/homebrew/droidlet.rb`
- **crates.io:** run `cargo login` then `cargo publish -p droidlet-core && cargo publish -p droidlet`

### Option B — Build from source

Requires **Rust 1.75+** — zero external crates, zero C toolchain required.

```bash
git clone https://github.com/Arhan-w/droidlet.git
cd droidlet
cargo test --workspace
cargo build --release --bin droidlet
```

---

## 🧰 Commands

### System & VMM
| Command | Description |
| --- | --- |
| `droidlet doctor [--json] [--probe-vm]` | Report OS, CPU, RAM, free disk, WHPX/KVM status, Android SDK & recommended preset |
| `droidlet vm-selftest [--json]` | Boot real 16-bit guest in WHPX via emulated NS16550A UART (`IN`/`OUT`/`HLT`) or probe KVM/HVF |
| `droidlet vm-selftest64 [--json]` | Boot real **64-bit IA-32e Long-Mode `x86_64` guest** in WHPX (4-level page tables + GDT + COM1) |
| `droidlet setup [--sdk-dir PATH] [--dry-run]` | One-command lean AOSP emulator & webcam-enabled AVD setup |
| `droidlet stop [name]` | Stop a running Android emulator cleanly |
| `droidlet vm-boot <bzImage> [options]` | Validate Linux `HdrS` `bzImage`, build E820 map & 4 KiB `boot_params` zero-page |
| `droidlet bench [--iters N] [--json]` | Benchmark sparse 1 GiB disk creation & WHPX/KVM/HVF boot min/median/max latency |

### Instance Lifecycle
| Command | Description |
| --- | --- |
| `droidlet create <name> [options]` | Create a sparse instance (`--preset`, `--ram`, `--disk`, `--cpus`, `--res`, `--dpi`, `--gpu`, `--image`, `--headless`) |
| `droidlet list [--json]` | List all instances with physical **allocated** vs. **virtual** disk size |
| `droidlet inspect <name>` | Inspect instance config and image magic headers (`ANDROID!`, EROFS, ext4, qcow2) |
| `droidlet config <name> <key> <value>` | Update a validated config key (`ram_mb`, `cpus`, `gpu`, `headless`, `adb_port`, etc.) |
| `droidlet clone <src> <dst>` | Clone config into a fresh sparse instance with a unique ADB port |
| `droidlet snapshot save <name> <tag>` | Save a lightweight instance snapshot |
| `droidlet snapshot list <name> [--json]` | List saved snapshots |
| `droidlet snapshot restore <name> <tag>` | Restore instance config from a snapshot |
| `droidlet remove <name>` | Delete an instance and its overlay disk |
| `droidlet start <name> [--avd <name>] [--dry-run]` | Launch Android window detached (auto-picks AVD + PC webcam + audio + low-RAM flags) |
| `droidlet avds [--json]` | List installed Android Virtual Devices (AVDs) |
| `droidlet cameras [--json]` | List host PC webcams & audio/mic devices for passthrough |
| `droidlet emu <rotate\|gps\|battery\|network\|kill>` | Send live sensor/device controls via `adb emu` |

### Android Dev & Input
| Command | Description |
| --- | --- |
| `droidlet devices [--json]` | List connected `adb` devices |
| `droidlet apk install <path> [-s <serial>]` | Install or reinstall an APK via `adb` |
| `droidlet apk inspect <path> [--json]` | Pure-Rust APK inspector: native ABIs (`arm64-v8a`/`x86_64`), DEX count, compatibility verdict |
| `droidlet screencap <out.png> [-s <serial>]` | Capture a live PNG screenshot via `adb` |
| `droidlet forward <local> <remote> [-s <serial>]` | Forward a TCP port via `adb` |
| `droidlet shell [-s <serial>] <args...>` | Run an `adb shell` command |
| `droidlet logcat [-s <serial>] [filters...]` | Stream `adb logcat` |
| `droidlet keymap init [dev\|wasd]` | Save a starter virtual multi-touch keymap JSON profile |
| `droidlet keymap list` | List saved keymap profiles |
| `droidlet keymap send <dev\|wasd> <key> [--size WxH]` | Inject a mapped touch/key event via `adb shell input` |
| `droidlet gui` | Open the native Win32 Apple HIG–inspired desktop UI |
| `droidlet serve [--bind IP] [--port 7788]` | **TailRemote-style** embedded Control Center web server + live JSON API (Windows/Linux/macOS/LAN/Tailscale) |

---

## 🏗 Architecture

```mermaid
flowchart LR
    CLI["droidlet CLI\n(cli.rs / main.rs)"] --> CORE["droidlet-core\n(0 external crates)"]
    GUI["Native Win32 GUI\n(win_gui.rs · HIG tokens)"] --> CORE
    CORE --> VMM["WHPX / KVM VMM\n(vmm.rs · IN/OUT/HLT)"]
    VMM --> DEV["Device Bus\n(devices.rs · NS16550A + virtio-mmio v2)"]
    CORE --> BZ["Linux Boot Loader\n(bzimage.rs · HdrS + E820 + zero-page)"]
    CORE --> HV["Hypervisor Probe\n(hypervisor.rs · WHPX / KVM)"]
    CORE --> IMG["Sparse Disks & Headers\n(image.rs · NTFS sparse / EROFS)"]
    CORE --> INST["Instance & Snapshots\n(instance.rs · clone / config / snap)"]
    CORE --> ADB["Android SDK & ADB\n(adb.rs · apk / screencap / forward)"]
    CORE --> INP["Keymap Engine\n(input.rs · JSON + adb input)"]
```

---

## 🤝 Contributing & Security

- See [CONTRIBUTING.md](CONTRIBUTING.md), [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md), and [SECURITY.md](SECURITY.md).
- Report bugs or propose features via [GitHub Issues](https://github.com/Arhan-w/droidlet/issues).
- Every release ships `.sha256` checksums generated in CI.

## License

Released under the [MIT License](LICENSE-MIT). Copyright © 2026 Arhan.
