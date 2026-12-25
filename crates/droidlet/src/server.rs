//! Zero-dependency embedded HTTP control center (`droidlet serve`).
//!
//! Inspired by TailRemote: serves the Apple HIG Control Center UI straight from
//! the single binary over loopback (default `127.0.0.1:7788`) or LAN/Tailscale
//! (`--bind 0.0.0.0`) with live JSON APIs backed by `droidlet-core`.

use droidlet_core::adb;
use droidlet_core::apk;
use droidlet_core::config::Preset;
use droidlet_core::doctor::run_doctor;
use droidlet_core::input::{list_saved_keymaps, KeymapProfile};
use droidlet_core::instance::{
    clone_instance, create_instance, list_instances, load_instance, next_available_adb_port,
    remove_instance, update_config_key,
};
use droidlet_core::media;
use droidlet_core::vmm;
use droidlet_core::{Error, Result};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::str::FromStr;

const EMBEDDED_UI: &str = include_str!("../../../ui/index.html");

/// Starts the single-binary HTTP control server and blocks until terminated.
pub fn serve(bind: &str, port: u16) -> Result<()> {
    let addr = format!("{bind}:{port}");
    let listener = TcpListener::bind(&addr)?;
    println!("droidlet v{} Control Center running", env!("CARGO_PKG_VERSION"));
    println!("  Open   : http://{addr}");
    if bind == "0.0.0.0" {
        println!("  Note   : Bound to all interfaces — use over trusted LAN or Tailscale only.");
    }
    println!("  Press Ctrl+C to stop.");

    for stream in listener.incoming() {
        match stream {
            Ok(sock) => {
                // Sequential/lightweight handler keeps RAM usage flat (~2 MB).
                let _ = handle_connection(sock);
            }
            Err(e) => eprintln!("accept error: {e}"),
        }
    }
    Ok(())
}

fn handle_connection(mut stream: TcpStream) -> std::io::Result<()> {
    let mut header_buf = Vec::with_capacity(8192);
    let mut tmp = [0u8; 8192];
    let header_end = loop {
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            return Ok(());
        }
        header_buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = find_bytes(&header_buf, b"\r\n\r\n") {
            break pos;
        }
        if header_buf.len() > 65_536 {
            return Ok(());
        }
    };

    let head = String::from_utf8_lossy(&header_buf[..header_end]);
    let Some(first_line) = head.lines().next() else {
        return Ok(());
    };
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_target = parts.next().unwrap_or("/");
    let (path, query) = raw_target.split_once('?').unwrap_or((raw_target, ""));

    // Handle binary APK upload for drag-and-drop inspect + install (max 150 MiB).
    let (status, content_type, body): (&'static str, &'static str, Vec<u8>) =
        if method == "POST" && path == "/api/apk/upload" {
            let content_len = head
                .lines()
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    if k.eq_ignore_ascii_case("content-length") {
                        v.trim().parse::<usize>().ok()
                    } else {
                        None
                    }
                })
                .unwrap_or(0);
            if content_len == 0 || content_len > 150 * 1024 * 1024 {
                (
                    "400 Bad Request",
                    "application/json",
                    b"{\"error\":\"invalid APK upload size (1B..150MiB)\"}".to_vec(),
                )
            } else {
                let mut payload = header_buf[header_end + 4..].to_vec();
                while payload.len() < content_len {
                    let remaining = content_len - payload.len();
                    let to_read = remaining.min(tmp.len());
                    let n = stream.read(&mut tmp[..to_read])?;
                    if n == 0 {
                        break;
                    }
                    payload.extend_from_slice(&tmp[..n]);
                }
                payload.truncate(content_len);
                handle_apk_upload(&payload, query)
            }
        } else if method == "GET" && path == "/api/screencap" {
            let serial = query_param(query, "serial");
            let sdk = adb::discover_sdk();
            match adb::screencap_bytes(&sdk, serial.as_deref()) {
                Ok(png) => ("200 OK", "image/png", png),
                Err(e) => {
                    let (_, _, s) = err_json("400 Bad Request", &e);
                    ("400 Bad Request", "application/json", s.into_bytes())
                }
            }
        } else {
            let (st, ct, s) = route(method, path, query);
            (st, ct, s.into_bytes())
        };

    let header = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(&body)?;
    stream.flush()
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn handle_apk_upload(data: &[u8], query: &str) -> (&'static str, &'static str, Vec<u8>) {
    let report = match apk::inspect_apk_bytes(data) {
        Ok(r) => r,
        Err(e) => {
            let (_, _, s) = err_json("400 Bad Request", &e);
            return ("400 Bad Request", "application/json", s.into_bytes());
        }
    };
    let should_install = query_param(query, "install").as_deref() == Some("1");
    let mut installed = false;
    let mut install_msg = String::new();
    if should_install {
        let tmp_apk = std::env::temp_dir().join("droidlet_upload.apk");
        if std::fs::write(&tmp_apk, data).is_ok() {
            let sdk = adb::discover_sdk();
            let serial = query_param(query, "serial");
            match adb::install_apk(&sdk, serial.as_deref(), &tmp_apk) {
                Ok(m) => {
                    installed = true;
                    install_msg = m;
                }
                Err(e) => {
                    install_msg = e.to_string();
                }
            }
            let _ = std::fs::remove_file(&tmp_apk);
        }
    }
    let body = format!(
        "{{\"report\":{},\"installed\":{},\"message\":\"{}\"}}",
        report.to_json(),
        installed,
        json_esc(&install_msg)
    );
    ("200 OK", "application/json", body.into_bytes())
}

fn route(method: &str, path: &str, query: &str) -> (&'static str, &'static str, String) {
    match (method, path) {
        ("GET", "/") | ("GET", "/index.html") => {
            ("200 OK", "text/html; charset=utf-8", EMBEDDED_UI.to_string())
        }
        ("GET", "/api/health") => (
            "200 OK",
            "application/json",
            format!("{{\"ok\":true,\"version\":\"{}\"}}", env!("CARGO_PKG_VERSION")),
        ),
        ("GET", "/api/doctor") => ("200 OK", "application/json", run_doctor().to_json()),
        ("GET", "/api/hardware") => (
            "200 OK",
            "application/json",
            media::discover_hardware().to_json(),
        ),
        ("GET", "/api/avds") => {
            let sdk = adb::discover_sdk();
            let list = sdk
                .avds
                .iter()
                .map(|a| format!("\"{}\"", json_esc(a)))
                .collect::<Vec<_>>()
                .join(",");
            (
                "200 OK",
                "application/json",
                format!(
                    "{{\"emulator_installed\":{},\"sdk_root\":{},\"avds\":[{list}]}}",
                    sdk.emulator.is_some(),
                    sdk.sdk_root
                        .as_ref()
                        .map(|p| format!("\"{}\"", json_esc(&p.to_string_lossy())))
                        .unwrap_or_else(|| "null".into())
                ),
            )
        }
        ("POST", "/api/instances/start") => {
            let Some(name) = query_param(query, "name") else {
                return err_json("400 Bad Request", &Error::InvalidInput("missing name".into()));
            };
            let inst = match load_instance(&name) {
                Ok(i) => i,
                Err(e) => return err_json("404 Not Found", &e),
            };
            let sdk = adb::discover_sdk();
            let avd_name = query_param(query, "avd")
                .or_else(|| sdk.avds.iter().find(|a| a.eq_ignore_ascii_case(&name)).cloned())
                .or_else(|| sdk.avds.first().cloned());
            let Some(avd) = avd_name else {
                return err_json(
                    "400 Bad Request",
                    &Error::NotFound(
                        "No Android AVD found yet — install emulator + system image on D:\\Android\\Sdk first."
                            .into(),
                    ),
                );
            };
            match adb::start_avd_detached(&sdk, &inst.config, &avd) {
                Ok(pid) => (
                    "200 OK",
                    "application/json",
                    format!(
                        "{{\"launched\":true,\"pid\":{pid},\"avd\":\"{}\",\"camera_back\":\"{}\",\"camera_front\":\"{}\",\"audio\":{}}}",
                        json_esc(&avd),
                        json_esc(&inst.config.camera_back),
                        json_esc(&inst.config.camera_front),
                        inst.config.audio
                    ),
                ),
                Err(e) => err_json("500 Internal Server Error", &e),
            }
        }
        ("POST", "/api/instances/config") => {
            let (Some(name), Some(key), Some(val)) = (
                query_param(query, "name"),
                query_param(query, "key"),
                query_param(query, "value"),
            ) else {
                return err_json(
                    "400 Bad Request",
                    &Error::InvalidInput("missing name, key, or value".into()),
                );
            };
            match update_config_key(&name, &key, &val) {
                Ok(_) => (
                    "200 OK",
                    "application/json",
                    format!("{{\"ok\":true,\"name\":\"{}\",\"key\":\"{}\",\"value\":\"{}\"}}", json_esc(&name), json_esc(&key), json_esc(&val)),
                ),
                Err(e) => err_json("400 Bad Request", &e),
            }
        }
        ("POST", "/api/emu") => {
            let cmd = query_param(query, "cmd").unwrap_or_default();
            let sdk = adb::discover_sdk();
            let res = match cmd.as_str() {
                "rotate" => adb::emu_control(&sdk, None, &["rotate"]),
                "gps" => {
                    let lat = query_param(query, "lat").unwrap_or_else(|| "28.6139".into());
                    let lon = query_param(query, "lon").unwrap_or_else(|| "77.2090".into());
                    adb::emu_control(&sdk, None, &["geo", "fix", &lon, &lat])
                }
                "battery" => {
                    let level = query_param(query, "level").unwrap_or_else(|| "85".into());
                    adb::emu_control(&sdk, None, &["power", "capacity", &level])
                }
                _ => Err(Error::InvalidInput("unknown emu cmd".into())),
            };
            match res {
                Ok(out) => (
                    "200 OK",
                    "application/json",
                    format!("{{\"ok\":true,\"output\":\"{}\"}}", json_esc(&out)),
                ),
                Err(e) => err_json("400 Bad Request", &e),
            }
        }
        ("POST", "/api/selftest") => match vmm::run_serial_selftest() {
            Ok(res) => ("200 OK", "application/json", res.to_json()),
            Err(e) => err_json("500 Internal Server Error", &e),
        },
        ("POST", "/api/selftest64") => match vmm::run_longmode_selftest() {
            Ok(res) => ("200 OK", "application/json", res.to_json()),
            Err(e) => err_json("500 Internal Server Error", &e),
        },
        ("POST", "/api/instances/stop") => {
            let port = query_param(query, "name")
                .and_then(|n| load_instance(&n).ok())
                .map(|i| if i.config.adb_port % 2 == 1 { i.config.adb_port.saturating_sub(1) } else { i.config.adb_port })
                .unwrap_or(5554);
            let sdk = adb::discover_sdk();
            match adb::stop_emulator(&sdk, port) {
                Ok(m) => ("200 OK", "application/json", format!("{{\"stopped\":true,\"port\":{port},\"message\":\"{}\"}}", json_esc(&m))),
                Err(e) => err_json("400 Bad Request", &e),
            }
        }
        ("GET", "/api/logcat") => {
            let lines = query_param(query, "lines")
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(80);
            let serial = query_param(query, "serial");
            let sdk = adb::discover_sdk();
            match adb::logcat_tail(&sdk, serial.as_deref(), lines) {
                Ok(text) => ("200 OK", "text/plain; charset=utf-8", text),
                Err(e) => err_json("400 Bad Request", &e),
            }
        }
        ("GET", "/api/instances") => match list_instances() {
            Ok(items) => {
                let rows: Vec<String> = items
                    .iter()
                    .map(|inst| {
                        let (used, virt) = inst
                            .disk_info
                            .as_ref()
                            .map(|d| (d.allocated_bytes, d.virtual_bytes))
                            .unwrap_or((0, 0));
                        format!(
                            "{{\"name\":\"{}\",\"preset\":\"{}\",\"ram_mb\":{},\"cpus\":{},\"allocated_bytes\":{},\"virtual_bytes\":{},\"adb_port\":{},\"camera_back\":\"{}\",\"camera_front\":\"{}\",\"audio\":{}}}",
                            inst.config.name,
                            inst.config.preset.as_str(),
                            inst.config.ram_mb,
                            inst.config.cpus,
                            used,
                            virt,
                            inst.config.adb_port,
                            json_esc(&inst.config.camera_back),
                            json_esc(&inst.config.camera_front),
                            inst.config.audio
                        )
                    })
                    .collect();
                ("200 OK", "application/json", format!("[{}]", rows.join(",")))
            }
            Err(e) => err_json("500 Internal Server Error", &e),
        },
        ("POST", "/api/instances") => {
            let name = match query_param(query, "name") {
                Some(n) => n,
                None => return err_json("400 Bad Request", &Error::InvalidInput("missing name".into())),
            };
            let preset_str = query_param(query, "preset").unwrap_or_else(|| "ultra-light".into());
            let preset = match Preset::from_str(&preset_str) {
                Ok(p) => p,
                Err(e) => return err_json("400 Bad Request", &e),
            };
            let port = next_available_adb_port();
            match create_instance(&name, preset, |c| c.adb_port = port) {
                Ok(inst) => (
                    "201 Created",
                    "application/json",
                    format!(
                        "{{\"name\":\"{}\",\"preset\":\"{}\",\"ram_mb\":{},\"cpus\":{},\"adb_port\":{}}}",
                        inst.config.name,
                        inst.config.preset.as_str(),
                        inst.config.ram_mb,
                        inst.config.cpus,
                        inst.config.adb_port
                    ),
                ),
                Err(e) => err_json("400 Bad Request", &e),
            }
        }
        ("POST", "/api/instances/clone") => {
            let (Some(src), Some(dst)) = (query_param(query, "src"), query_param(query, "dst")) else {
                return err_json(
                    "400 Bad Request",
                    &Error::InvalidInput("missing src or dst".into()),
                );
            };
            match clone_instance(&src, &dst) {
                Ok(inst) => (
                    "201 Created",
                    "application/json",
                    format!(
                        "{{\"name\":\"{}\",\"adb_port\":{}}}",
                        inst.config.name, inst.config.adb_port
                    ),
                ),
                Err(e) => err_json("400 Bad Request", &e),
            }
        }
        ("POST", "/api/instances/delete") => {
            let Some(name) = query_param(query, "name") else {
                return err_json("400 Bad Request", &Error::InvalidInput("missing name".into()));
            };
            match remove_instance(&name) {
                Ok(_) => ("200 OK", "application/json", format!("{{\"removed\":\"{name}\"}}")),
                Err(e) => err_json("404 Not Found", &e),
            }
        }
        ("GET", "/api/devices") => {
            let sdk = adb::discover_sdk();
            match adb::list_devices(&sdk) {
                Ok(list) => {
                    let rows: Vec<String> = list
                        .iter()
                        .map(|d| {
                            format!(
                                "{{\"serial\":\"{}\",\"state\":\"{}\",\"details\":\"{}\"}}",
                                json_esc(&d.serial),
                                json_esc(&d.state),
                                json_esc(&d.details)
                            )
                        })
                        .collect();
                    ("200 OK", "application/json", format!("[{}]", rows.join(",")))
                }
                Err(e) => err_json("500 Internal Server Error", &e),
            }
        }
        ("GET", "/api/keymaps") => {
            let rows: Vec<String> = list_saved_keymaps()
                .iter()
                .map(|k| format!("\"{}\"", json_esc(k)))
                .collect();
            ("200 OK", "application/json", format!("[{}]", rows.join(",")))
        }
        ("POST", "/api/keymaps/init") => {
            let tmpl = query_param(query, "template").unwrap_or_else(|| "dev".into());
            let profile = match tmpl.as_str() {
                "dev" | "dev-default" => KeymapProfile::default_dev(),
                "wasd" | "wasd-lite" => KeymapProfile::default_wasd(),
                _ => {
                    return err_json(
                        "400 Bad Request",
                        &Error::InvalidInput("template must be dev or wasd".into()),
                    )
                }
            };
            match profile.save() {
                Ok(p) => (
                    "200 OK",
                    "application/json",
                    format!("{{\"saved\":\"{}\"}}", json_esc(&p.to_string_lossy())),
                ),
                Err(e) => err_json("500 Internal Server Error", &e),
            }
        }
        _ => (
            "404 Not Found",
            "application/json",
            "{\"error\":\"not found\"}".into(),
        ),
    }
}

fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=')?;
        if k == key {
            return Some(url_decode(v));
        }
    }
    None
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    out.push(b);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn json_esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn err_json(status: &'static str, err: &Error) -> (&'static str, &'static str, String) {
    (
        status,
        "application/json",
        format!("{{\"error\":\"{}\"}}", json_esc(&err.to_string())),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_and_404_routes_work() {
        let (status, ct, body) = route("GET", "/api/health", "");
        assert_eq!(status, "200 OK");
        assert_eq!(ct, "application/json");
        assert!(body.contains("\"ok\":true"));

        let (s404, _, _) = route("GET", "/nope", "");
        assert_eq!(s404, "404 Not Found");
    }

    #[test]
    fn parses_url_encoded_query_params() {
        assert_eq!(query_param("name=dev-1&preset=ultra-light", "name").as_deref(), Some("dev-1"));
        assert_eq!(query_param("name=my%20app", "name").as_deref(), Some("my app"));
    }
}
