# Contributing to droidlet

Thank you for helping make Android development and testing lighter and faster!

## Philosophy

`droidlet` follows three core rules:

1. **Tiny & zero-bloat:** Prefer Rust `std` and OS-native APIs before adding external crates. Every dependency must justify its binary size and compile-time cost.
2. **Honest & verifiable:** Every claim, benchmark, and feature status in docs must be reproducible on real hardware. No fake stubs or placeholder metrics.
3. **Accessible & crisp UI:** Follow the Apple HIG principles and verified ≥ 4.5:1 contrast floor across both Light and Dark themes (no manual theme switch — follow the OS setting).

## Development Setup

Requires Rust `1.75+`. No C toolchain or Node packages are needed for the Rust workspace.

```bash
git clone https://github.com/Arhan-w/droidlet.git
cd droidlet
cargo test --workspace
cargo build --release --bin droidlet
```

On Windows with WHPX enabled, verify the hardware hypervisor micro-VMM directly:

```bash
./target/release/droidlet.exe vm-selftest
```

## Making Changes

1. Open an issue first for large architectural features (e.g., `v0.2` Linux `bzImage`/PVH loader, `virtio-blk`, `virtio-net`, `gfxstream`).
2. Keep PRs focused, formatted (`cargo fmt`), and warning-free (`cargo test --workspace`).
3. Add unit tests for new parsing, image-header, or config logic in `crates/droidlet-core`.
4. Avoid introducing external crates into `droidlet-core` without discussion.

## Reporting Bugs

Please include the output of `droidlet doctor --json` along with your OS, CPU virtualization status, and reproduction steps.

## License

By contributing, you agree that your contributions will be licensed under the [MIT License](LICENSE-MIT).
