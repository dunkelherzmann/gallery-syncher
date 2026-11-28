//! Hands the app its version: VERSION plus the commits since it changed (scripts/version.sh).
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=../VERSION");
    println!("cargo:rerun-if-changed=../.git/logs/HEAD");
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
