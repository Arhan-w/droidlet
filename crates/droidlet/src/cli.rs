//! Zero-dependency CLI argument helpers and help text.

/// Prints the top-level usage banner for `droidlet`.
pub fn print_help() {
    println!(
        "\
droidlet {} — ultra-light Android emulator runner & dev toolkit

USAGE:
    droidlet <COMMAND> [OPTIONS]

COMMANDS:
    doctor [--json] [--probe-vm]       Check RAM, disk, WHPX/KVM, and Android SDK
    vm-selftest                        Boot a real x86 guest in WHPX (COM1 serial proof)
    create <name> [options]            Create a sparse, low-footprint instance
        --preset <ultra-light|dev|balanced>   (default: ultra-light)
        --ram <MB>                            Override guest RAM
        --disk <MB>                           Override sparse disk size
        --cpus <N>                            Override vCPU count
        --res <WxH>                           Display size (e.g. 720x1280)
        --dpi <N>                             Display density
        --gpu <auto|host|software|off>        GPU mode
        --api <N>                             Target Android API level
        --image <path>                        Optional base system/boot image
        --headless                            Disable display window
    list                               List all instances and actual disk usage
    inspect <name>                     Inspect instance config and disk header
    remove <name>                      Delete an instance and its overlay disk
    start <name> [--avd <name>] [--dry-run]
                                       Launch via lean emulator/QEMU backend
    devices                            List connected adb devices
    apk install <path> [-s <serial>]   Install an APK via adb
    shell [-s <serial>] <args...>      Run an adb shell command
    logcat [-s <serial>] [filters...]  Stream adb logcat
    keymap init [dev|wasd]             Save a starter keymap profile JSON
    gui                                Open the lightweight native status window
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
