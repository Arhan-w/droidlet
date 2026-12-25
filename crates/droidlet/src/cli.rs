//! Zero-dependency CLI argument helpers and help text.

/// Prints the top-level usage banner for `droidlet`.
pub fn print_help() {
    println!(
        "\
droidlet {} — ultra-light Android emulator runner, dev toolkit & micro-VMM

USAGE:
    droidlet <COMMAND> [OPTIONS]

SYSTEM & VMM:
    doctor [--json] [--probe-vm]       Check RAM, disk, WHPX/KVM, and Android SDK
    vm-selftest [--json]               Boot real 16-bit guest in WHPX via NS16550A UART
    vm-selftest64 [--json]             Boot real 64-bit Long-Mode x86_64 guest in WHPX
    vm-boot <bzImage> [options]        Inspect/plan Linux kernel boot & E820 zero-page
    bench [--iters N] [--json]         Benchmark sparse disk & WHPX/KVM/HVF boot latency
        --initrd <path>                       Optional initramfs path
        --cmdline <str>                       Kernel command line (default: console=ttyS0)
        --ram <MB>                            Guest RAM size (default: 512)
        --inspect                             Validate header & memory layout only

INSTANCES:
    create <name> [options]            Create a sparse, low-footprint instance
        --preset <ultra-light|dev|balanced>   (default: ultra-light)
        --ram <MB>  --disk <MB>  --cpus <N>   Override resource limits
        --res <WxH> --dpi <N>                 Display size & density
        --gpu <auto|host|software|off>        GPU mode
        --api <N>   --image <path>            Android API level & base image
        --headless                            Disable display window
    list [--json]                      List all instances and actual disk usage
    inspect <name>                     Inspect instance config and disk header
    config <name> <key> <value>        Update a validated config key
    clone <src> <dst>                  Clone config into a fresh sparse instance
    snapshot <save|list|restore> ...   Manage lightweight instance snapshots
    remove <name>                      Delete an instance and its overlay disk
    start <name> [--avd <name>] [--dry-run]
                                       Launch Android (auto-picks AVD + webcam/audio)
    stop [name]                        Stop a running Android emulator cleanly
    setup [--sdk-dir PATH] [--api 34] [--avd NAME] [--ram MB] [--dry-run]
                                       Install lean AOSP emulator & tuned AVD
    avds [--json]                      List installed Android Virtual Devices
    cameras [--json]                   List host PC webcams & audio/mic devices
    emu <rotate|gps|battery|network|kill> [-s <serial>]
                                       Send live sensor/device controls via adb emu

ANDROID DEV & INPUT:
    devices [--json]                   List connected adb devices
    apk install <path> [-s <serial>]   Install an APK via adb
    apk inspect <path> [--json]        Inspect APK ABIs, DEX count & x86_64 readiness
    screencap <out.png> [-s <serial>]  Capture a live PNG screenshot via adb
    forward <local> <remote> [-s <s>]  Forward a TCP port via adb
    shell [-s <serial>] <args...>      Run an adb shell command
    logcat [-s <serial>] [filters...]  Stream adb logcat
    keymap init [dev|wasd]             Save a starter keymap profile JSON
    keymap list                        List saved keymap profiles
    keymap send <dev|wasd> <key> [--size WxH] [-s <serial>]
                                       Inject a mapped touch/key event via adb

UI & META:
    gui                                Open the Apple HIG–inspired native Win32 UI
    serve [--bind IP] [--port 7788]    Serve live Control Center UI (LAN / Tailscale)
    version                            Print version
    help                               Print this help message
",
        env!("CARGO_PKG_VERSION")
    );
}

/// Parses a `WxH` resolution string like `720x1280`.
pub fn parse_resolution(spec: &str) -> Result<(u32, u32), String> {
    let lower = spec.to_ascii_lowercase();
    let (w, h) = lower
        .split_once('x')
        .ok_or_else(|| format!("invalid resolution '{spec}' (expected WxH, e.g. 720x1280)"))?;
    let width = w
        .trim()
        .parse::<u32>()
        .map_err(|_| format!("invalid width '{w}'"))?;
    let height = h
        .trim()
        .parse::<u32>()
        .map_err(|_| format!("invalid height '{h}'"))?;
    Ok((width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_res_string() {
        assert_eq!(parse_resolution("720x1280").unwrap(), (720, 1280));
        assert_eq!(parse_resolution("1080X1920").unwrap(), (1080, 1920));
        assert!(parse_resolution("720").is_err());
    }
}
