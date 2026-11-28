//! Hands the app its version: VERSION plus the commits since it changed (scripts/version.sh).
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=../VERSION");
    println!("cargo:rerun-if-changed=../.git/logs/HEAD");
    println!("cargo:rerun-if-changed=../version.txt");
    // A build without git history (the Linux Flatpak) gets the version from version.txt, which its build script writes.
    if let Some(v) = std::fs::read_to_string("../version.txt").ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty()) {
        println!("cargo:rustc-env=GS_VERSION={v}");
        return;
    }
    let counted = Command::new("sh")
        .arg("../scripts/version.sh")
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .filter(|v| !v.is_empty());
    let version = counted.unwrap_or_else(|| format!("{}.0", std::fs::read_to_string("../VERSION").unwrap_or_default().trim()));
    println!("cargo:rustc-env=GS_VERSION={version}");
}
