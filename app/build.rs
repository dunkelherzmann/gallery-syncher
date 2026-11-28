//! Hands the app its version: VERSION plus the commits since it changed (as scripts/version.sh counts them, asked of
//! git directly so it works where there is no `sh`, as on Windows). On Windows it also gives both programs the
//! app's icon (windows/app.ico, drawn by icon/make.sh) and their file details.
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
    let written = std::fs::read_to_string("../version.txt").ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    let base = std::fs::read_to_string("../VERSION").unwrap_or_default().trim().to_string();
    let patch = git(&["log", "-1", "--format=%H", "--", "../VERSION"]).and_then(|since| git(&["rev-list", "--count", &format!("{since}..HEAD")])).unwrap_or_else(|| "0".into());
    let version = written.unwrap_or(format!("{base}.{patch}"));
    println!("cargo:rustc-env=GS_VERSION={version}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        windows_resources(&version);
    }
}

#[cfg(windows)]
fn windows_resources(version: &str) {
    println!("cargo:rerun-if-changed=../windows/app.ico");
    let mut parts: Vec<u32> = version.split('.').filter_map(|p| p.parse().ok()).collect();
    parts.resize(4, 0);
    let numbers = parts.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
    let icon = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../windows/app.ico");
    let rc = format!(
        r#"#pragma code_page(65001)
1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "dunkelherzmann"
      VALUE "FileDescription", "Gallery Syncher"
      VALUE "FileVersion", "{version}"
      VALUE "ProductName", "Gallery Syncher"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        icon = icon.display().to_string().replace('\\', "\\\\"),
    );
    let path = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("app.rc");
    std::fs::write(&path, rc).unwrap();
    embed_resource::compile(&path, embed_resource::NONE).manifest_optional().unwrap();
}

#[cfg(not(windows))]
fn windows_resources(_: &str) {}
