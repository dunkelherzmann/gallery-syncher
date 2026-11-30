//! Works out the version, for everything that says it (`gs_core::VERSION`): VERSION plus the commits since it changed (as
//! scripts/version.sh counts them, asked of git directly so it works where there is no `sh`, as on Windows).
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty())
}

fn main() {
    println!("cargo:rerun-if-changed=../VERSION");
    if let Some(head) = git(&["rev-parse", "--git-path", "logs/HEAD"]) {
        println!("cargo:rerun-if-changed={head}");
    }
    println!("cargo:rerun-if-changed=../version.txt");
    // A build without git history (the Linux Flatpak) gets the version from version.txt, which its build script writes.
    // With the history it isn't read: one left by an earlier build would say an old version.
    let written = std::fs::read_to_string("../version.txt").ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    let base = std::fs::read_to_string("../VERSION").unwrap_or_default().trim().to_string();
    let patch = git(&["log", "-1", "--format=%H", "--", "../VERSION"]).and_then(|since| git(&["rev-list", "--count", &format!("{since}..HEAD")]));
    let version = patch.map(|p| format!("{base}.{p}")).or(written).unwrap_or_else(|| format!("{base}.0"));
    println!("cargo:rustc-env=GS_VERSION={version}");
    // For app/build.rs, as DEP_GS_CORE_VERSION.
    println!("cargo:version={version}");
}
