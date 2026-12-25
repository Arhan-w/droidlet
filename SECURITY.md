# Security Policy

## Supported Versions

| Version | Supported |
| --- | --- |
| `2.0.x` | Yes |
| `1.3.x` | Maintenance (upgrade to `2.0.x`) |
| `1.2.x` | Maintenance (upgrade to `1.3.x`) |
| `1.1.x` | Maintenance (upgrade to `1.2.x`) |
| `1.0.x` | Maintenance (upgrade to `1.1.x`) |
| `0.1.x` | No |

## Scope

Security-sensitive areas in `droidlet` include:

- **Hypervisor & VMM (`vmm.rs`, `hypervisor.rs`):** Guest-to-host memory mapping (`WHvMapGpaRange`), VM exit handling, and register manipulation.
- **Filesystem & instances (`instance.rs`, `image.rs`):** Instance name validation (path traversal prevention) and sparse disk creation.
- **External process execution (`adb.rs`):** Argument passing to `adb`, `emulator`, and `qemu-system-x86_64`.

## Reporting a Vulnerability

Please **do not** open a public issue for security vulnerabilities. Use GitHub's **Private Vulnerability Reporting** feature on `https://github.com/Arhan-w/droidlet/security` to disclose details privately, including reproduction steps and affected commit/release.
