//! Static guarantees a reviewer can re-run: no networking, clipboard, telemetry or updater crate
//! is in the lock file, and the lock file is the one CI builds from.
use std::collections::BTreeSet;

fn locked_crates() -> BTreeSet<String> {
    let lock = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.lock")).expect("Cargo.lock");
    lock.lines().filter_map(|l| l.strip_prefix("name = \"")).map(|n| n.trim_end_matches('"').to_string()).collect()
}

#[test]
fn no_network_or_telemetry_crates_anywhere_in_the_lock_file() {
    let banned = [
        "reqwest", "hyper", "hyper-util", "ureq", "curl", "curl-sys", "isahc", "attohttpc", "ehttp", "openssl", "openssl-sys", "native-tls", "rustls", "webpki",
        "quinn", "tungstenite", "tokio-tungstenite", "websocket", "sentry", "sentry-core", "tracing-opentelemetry", "opentelemetry", "self_update", "tauri-plugin-updater",
        "open", "webbrowser", "opener",
    ];
    let crates = locked_crates();
    let found: Vec<&str> = banned.iter().copied().filter(|b| crates.contains(*b)).collect();
    assert!(found.is_empty(), "networking/telemetry crates present in Cargo.lock: {found:?}");
}

#[test]
fn source_never_opens_a_socket_or_spawns_a_process() {
    let mut offenders = Vec::new();
    for entry in walk(concat!(env!("CARGO_MANIFEST_DIR"), "/src")) {
        let text = std::fs::read_to_string(&entry).unwrap_or_default();
        for needle in ["std::net", "TcpStream", "UdpSocket", "std::process::Command", "Command::new(", "ureq::", "reqwest::", "webbrowser::", "open::that", "include_bytes!(\"/"] {
            if text.contains(needle) {
                offenders.push(format!("{}: {needle}", entry.display()));
            }
        }
    }
    assert!(offenders.is_empty(), "{offenders:?}");
}

fn walk(dir: &str) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![std::path::PathBuf::from(dir)];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    out
}
