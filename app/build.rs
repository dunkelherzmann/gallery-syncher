//! On Windows, gives both programs the app's icon (windows/app.ico, drawn by icon/make.sh) and their file details, with
//! the version core/build.rs worked out.

fn main() {
    let version = std::env::var("DEP_GS_CORE_VERSION").expect("core/build.rs passes the version on");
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
