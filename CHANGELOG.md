# Changelog

All notable changes to `droidlet` are documented in this file.

## [0.1.0] - 2026-12-25

### Added
- Zero-dependency pure Rust workspace (`droidlet-core` + `droidlet`).
- Ultra-lean release profile (`opt-level = "z"`, LTO, single codegen unit, `panic = "abort"`, stripped) producing a `465 KiB` Windows binary.
- Pure-Rust WHPX micro-VMM (`vmm.rs`) + `droidlet vm-selftest`: maps guest RAM (`VirtualAlloc` + `WHvMapGpaRange`), creates vCPU 0, boots real-mode x86 code, emulates COM1 (`0x3F8`) serial exits, and halts cleanly in ~42 ms.
- Dynamic Windows `WinHvPlatform.dll` (WHPX) probe + live partition lifecycle smoke test (`create -> set vCPU -> setup -> delete`) and Linux `/dev/kvm` probe.
- OS-level sparse disk creation (`FSCTL_SET_SPARSE` on NTFS) and image header detection (`ANDROID!`, EROFS, ext4, qcow2).
- Multi-instance manager with presets (`ultra-light`, `dev`, `balanced`) and TOML-lite config persistence.
- Host diagnostics (`droidlet doctor`, `--json`, `--probe-vm`) with automatic preset recommendation.
- Android SDK discovery, `adb` helpers (`devices`, `apk install`, `shell`, `logcat`), and low-RAM launch flag builders for `emulator` and `qemu-system-x86_64`.
- Keymap profile generator (`droidlet keymap init [dev|wasd]`).
- Apple-HIG-inspired native Win32 desktop UI (`droidlet gui`) with automatic Light/Dark mode, DWM title bar, DPI awareness, inset grouped cards, live instance/device/keymap actions, and toast feedback.
- Standalone single-file web UI preview (`ui/index.html`) following `dickwu/apple-design-skill` tokens (all 14 Light/Dark contrast pairs verified ≥ 4.5:1).
- MIT license and GitHub Actions CI/release workflow.
