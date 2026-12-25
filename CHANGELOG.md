# Changelog

All notable changes to `droidlet` are documented in this file.

## [2.0.0] - 2026-12-25

### Added (Track 1 — UX Pack)
- **Automated `droidlet setup` (`droidlet-core::setup`):** One-command provisioning discovering JDK 17+ and `sdkmanager`, installing the emulator + lean AOSP image, and generating a tuned AVD (`PlayStore.enabled=false`, `swiftshader_indirect`, `webcam0`, quick-boot).
- **Quick-Boot Warm Snapshots:** Added `quick_boot = true` default (`-snapshot droidlet-<name>`) for fast repeat boots.
- **Stop Command & Live APIs:** Added `droidlet stop [name]`, `POST /api/instances/stop`, `GET /api/screencap` (live PNG stream), `GET /api/logcat?lines=N`, and **`POST /api/apk/upload`** (binary upload with pure-Rust ABI inspection + `adb install`).
- **Upgraded Live Control Center (`ui/index.html`):** Added **Drag & Drop APK Installer**, **Stop** button, **Live Screenshot** & **Logcat Viewer** inside Devices, and **64-bit WHPX** diagnostics trigger.

### Added (Track 2 — Packaging)
- Added ready-to-submit manifests under `packaging/`:
  - Scoop (`packaging/scoop/droidlet.json`)
  - WinGet (`packaging/winget/Arhan.droidlet.yaml`)
  - Homebrew (`packaging/homebrew/droidlet.rb`)

### Added (Track 3 — 64-bit Long-Mode WHPX Core)
- **Pure-Rust `x86_64` Page Tables & GDT (`droidlet-core::longmode`):** Builds 4-level identity-mapped page tables (`PML4 -> PDPT -> PD`, 512 × 2 MiB huge pages covering 1 GiB) and flat 64-bit GDT.
- **Real 64-bit Long-Mode Guest Boot (`droidlet vm-selftest64`):** Switches WHPX vCPU 0 directly into IA-32e 64-bit Long Mode (`CR3`, `CR4.PAE`, `EFER.LME|LMA`, `CR0.PG|PE`, `GDTR`, `CS.L=1`), executes RIP-relative `x86_64` code printing **`"Hi from 64-bit WHPX!"`** over emulated `NS16550A` COM1 (`21` exits, **`9.21 ms` warm / `11.96 ms` cold**).

### Metrics
- Release binary: **`618.0 KiB`** (`632,832 bytes`, **0 external crates**).
- Tests: **`25 / 25`** passing, 0 compiler warnings.

## [1.3.0] - 2026-12-25

### Added
- **PC Webcam & Audio/Mic Discovery (`droidlet-core::media`):** Cross-platform host peripheral detection (Windows `Win32_PnPEntity` / `Win32_SoundDevice`, Linux V4L2 / ALSA, macOS `system_profiler`), exposed via `droidlet cameras [--json]` and `GET /api/hardware`.
- **Real Webcam Passthrough & Peripherals in Instances:** Added `camera_front`, `camera_back` (`webcam0`, `emulated`, `virtualscene`, `none`), `audio`, and `network_speed` config fields wired directly to `-camera-front`, `-camera-back`, `-no-audio`, and `-netspeed`.
- **Fixed One-Click Android Launch:** `droidlet start <name>` now auto-selects an explicit `--avd`, a matching AVD name, or the first installed AVD, and spawns the emulator window detached with proper `ANDROID_SDK_ROOT` / `ANDROID_AVD_HOME` env vars (also supporting split installs such as `D:\Android\Sdk`).
- **AVD Discovery & Live Emulator Controls:** Added `droidlet avds [--json]`, `droidlet emu <rotate|gps|battery|network|kill>`, plus live `GET /api/avds`, `POST /api/instances/start`, `POST /api/instances/config`, and `POST /api/emu` endpoints.
- **Upgraded Live Control Center (`ui/index.html`):** Added **Launch Android** and **Switch Cam** buttons per instance, real PC webcam & audio readouts, AVD status, and quick **Rotate Screen / Set GPS / Battery 100%** controls.

## [1.2.0] - 2026-12-25

### Added
- **TailRemote-Style Embedded Control Center (`droidlet serve`):** Zero-dependency HTTP server (`std::net::TcpListener`) serving the Apple HIG web UI directly from inside the binary on `127.0.0.1:7788` (or `--bind 0.0.0.0` over LAN/Tailscale), with live JSON APIs (`/api/health`, `/api/doctor`, `/api/selftest`, `/api/instances`, `/api/instances/clone`, `/api/instances/delete`, `/api/devices`, `/api/keymaps`, `/api/keymaps/init`). Works cross-platform on Windows, Linux, and macOS!
- **Pure-Rust APK Inspector (`droidlet apk inspect <path.apk> [--json]`):** Reads ZIP central directory records without external crates to report compressed/uncompressed size, `classes*.dex` count, manifest/resources presence, native ABIs (`arm64-v8a`, `x86_64`, etc.), and immediate emulator compatibility verdict (`native-x86_64`, `pure-java-kotlin`, `arm-only`).
- **Built-in Benchmark Suite (`droidlet bench [--iters N] [--json]`):** Measures real sparse `1 GiB` disk creation + min/median/max hypervisor guest boot latency.

## [1.1.0] - 2026-12-25

### Added
- **First-class macOS support (Apple Silicon `arm64` & Intel `x86_64`):**
  - Dynamic `Hypervisor.framework` (`HVF`) probe via `sysctlbyname("kern.hv_support")` + `dlopen`/`dlsym` `hv_vm_create`/`hv_vm_destroy` lifecycle probe in `hypervisor.rs` and `vmm.rs` (zero external crates).
  - Real macOS RAM (`hw.memsize` + `vm_stat` available estimate) and free disk (`df -Pk`) reporting in `doctor.rs`.
  - macOS Android SDK discovery (`~/Library/Android/sdk`), `qemu-system-aarch64` detection, and `-accel hvf` support in `adb.rs`.
  - Native macOS data path (`~/Library/Application Support/droidlet`).
  - Apple hypervisor entitlement plist (`entitlements/droidlet.entitlements`) for ad-hoc signing (`codesign --force --sign - --entitlements entitlements/droidlet.entitlements`).
  - GitHub Actions CI matrix now builds & tests natively on **`macos-latest`** and publishes **`droidlet-macos-arm64.tar.gz`** and **`droidlet-macos-x86_64.tar.gz`** with `.sha256` checksums.

## [1.0.0] - 2026-12-25

### Added
- **Emulated Device Bus (`droidlet-core::devices`):** Full NS16550A UART (`0x3F8..=0x3FF`) with `DLAB`, `LSR`, `IER`, `IIR`, `LCR`, `MCR`, `SCR`, RX queue, and TX buffer; `IoPortBus` routing COM1, PIC 8259, CMOS/RTC, POST `0x80`, and i8042 reset (`0xFE`); and `virtio-mmio` v2 transport descriptor (`"virt"`, version `2`, feature negotiation).
- **Linux `bzImage` Boot Protocol Loader (`droidlet-core::bzimage`):** Validates `0xAA55` / `HdrS` (`0x53726448`), computes kernel/initrd layout, generates E820 memory map and 4 KiB `boot_params` zero-page, exposed via `droidlet vm-boot <bzImage>`.
- **Cross-Platform VMM (`vmm.rs`):** Windows WHPX now handles bidirectional `IN`/`OUT` I/O port exits through `IoPortBus` (verified live: `"Hi from WHPX v1!"`, `18` exits, `8.31 ms` warm / `36.93 ms` cold). Linux adds raw `ioctl(KVM_GET_API_VERSION)` probe.
- **Full Instance Lifecycle:** Added `clone`, `config <name> <key> <value>`, and `snapshot <save|list|restore>`.
- **Android Dev & Keymap Injection:** Added `screencap <out.png>`, `forward <local> <remote>`, `keymap list`, and `keymap send <dev|wasd> <key>` translating normalized touch bindings to `adb shell input`.
- **Machine-Readable CLI:** Added `--json` output to `vm-selftest`, `list`, `devices`, and `snapshot list`.
- **Native Win32 HIG UI:** Added **Clone** button per instance row and live `IN`/`OUT` UART metrics in Overview.
- **Release Integrity:** GitHub Actions now attaches `.sha256` checksum files for Windows & Linux archives.

### Metrics
- Release binary: **`499.5 KiB`** (`511,488 bytes`, still under 0.5 MiB with zero external crates).
- Tests: **`17 / 17`** passing with zero warnings.

## [0.1.0] - 2026-12-25

### Added
- Zero-dependency pure Rust workspace (`droidlet-core` + `droidlet`).
- Ultra-lean release profile (`opt-level = "z"`, LTO, single codegen unit, `panic = "abort"`, stripped) producing a `465 KiB` Windows binary.
- Pure-Rust WHPX micro-VMM (`vmm.rs`) + `droidlet vm-selftest`: maps guest RAM (`VirtualAlloc` + `WHvMapGpaRange`), creates vCPU 0, boots real-mode x86 code, emulates COM1 (`0x3F8`) serial exits, and halts cleanly.
- Dynamic Windows `WinHvPlatform.dll` (WHPX) probe + live partition lifecycle smoke test and Linux `/dev/kvm` probe.
- OS-level sparse disk creation (`FSCTL_SET_SPARSE` on NTFS) and image header detection (`ANDROID!`, EROFS, ext4, qcow2).
- Multi-instance manager with presets (`ultra-light`, `dev`, `balanced`) and TOML-lite config persistence.
- Apple-HIG-inspired native Win32 desktop UI (`droidlet gui`) + standalone web UI preview (`ui/index.html`), 14/14 contrast pairs ≥ 4.5:1.
- MIT license, community templates, visuals, demo GIF/MP4, and GitHub Actions CI/release workflow.
