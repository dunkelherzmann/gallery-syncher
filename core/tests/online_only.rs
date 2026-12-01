//! Files Windows keeps only online (iCloud for Windows, OneDrive): listing them and showing their preview downloads
//! nothing. Each test makes a placeholder of its own in a temporary folder, with the test as the cloud provider that
//! counts the downloads asked for; no real cloud folder is touched.
#![cfg(windows)]

use chrono::{NaiveDate, NaiveDateTime, Utc};
use gs_core::asset::{Asset, Kind, Origin};
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use windows::core::{GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::NTSTATUS;
use windows::Win32::Storage::CloudFilters::*;
use windows::Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_OFFLINE, FILE_BASIC_INFO};

const RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(Some(0)).collect()
}

struct Cloud {
    bytes: Vec<u8>,
    fetches: AtomicUsize,
}

/// A folder the test plays the cloud provider of, holding one online-only file.
struct Online {
    path: PathBuf,
    cloud: Box<Cloud>,
    key: CF_CONNECTION_KEY,
    root: HSTRING,
    _dir: tempfile::TempDir,
}

unsafe extern "system" fn fetch(info: *const CF_CALLBACK_INFO, _: *const CF_CALLBACK_PARAMETERS) {
    unsafe {
        let info = &*info;
        let cloud = &*(info.CallbackContext as *const Cloud);
        cloud.fetches.fetch_add(1, Ordering::SeqCst);
        let op = CF_OPERATION_INFO {
            StructSize: std::mem::size_of::<CF_OPERATION_INFO>() as u32,
            Type: CF_OPERATION_TYPE_TRANSFER_DATA,
            ConnectionKey: info.ConnectionKey,
            TransferKey: info.TransferKey,
            ..Default::default()
        };
        let mut p = CF_OPERATION_PARAMETERS { ParamSize: std::mem::size_of::<CF_OPERATION_PARAMETERS>() as u32, ..Default::default() };
        p.Anonymous.TransferData = CF_OPERATION_PARAMETERS_0_0 {
            CompletionStatus: NTSTATUS(0),
            Buffer: cloud.bytes.as_ptr() as *const c_void,
            Offset: 0,
            Length: cloud.bytes.len() as i64,
            ..Default::default()
        };
        let _ = CfExecute(&op, &mut p);
    }
}

impl Online {
    fn new(name: &str, bytes: Vec<u8>) -> Online {
        let dir = tempfile::tempdir().unwrap();
        let root = HSTRING::from(dir.path().as_os_str());
        let cloud = Box::new(Cloud { bytes, fetches: AtomicUsize::new(0) });
        let (provider, version) = (HSTRING::from("Gallery Syncher test"), HSTRING::from("1"));
        let id = b"test";
        unsafe {
            let registration = CF_SYNC_REGISTRATION {
                StructSize: std::mem::size_of::<CF_SYNC_REGISTRATION>() as u32,
                ProviderName: PCWSTR(provider.as_ptr()),
                ProviderVersion: PCWSTR(version.as_ptr()),
                ProviderId: GUID::from_u128(0x6a1f_30c2_77de_4b0e_9a54_0d2c_91b7_e001),
                ..Default::default()
            };
            let policies = CF_SYNC_POLICIES {
                StructSize: std::mem::size_of::<CF_SYNC_POLICIES>() as u32,
                Hydration: CF_HYDRATION_POLICY { Primary: CF_HYDRATION_POLICY_FULL, ..Default::default() },
                Population: CF_POPULATION_POLICY { Primary: CF_POPULATION_POLICY_ALWAYS_FULL, ..Default::default() },
                ..Default::default()
            };
            CfRegisterSyncRoot(&root, &registration, &policies, CF_REGISTER_FLAG_NONE).expect("register the test's cloud folder");
            let table = [
                CF_CALLBACK_REGISTRATION { Type: CF_CALLBACK_TYPE_FETCH_DATA, Callback: Some(fetch) },
                CF_CALLBACK_REGISTRATION { Type: CF_CALLBACK_TYPE_NONE, Callback: None },
            ];
            let key = CfConnectSyncRoot(&root, table.as_ptr(), Some(&*cloud as *const Cloud as *const c_void), CF_CONNECT_FLAG_NONE).expect("connect");
            let file = HSTRING::from(name);
            let now = 133_000_000_000_000_000i64;
            let mut made = [CF_PLACEHOLDER_CREATE_INFO {
                RelativeFileName: PCWSTR(file.as_ptr()),
                FsMetadata: CF_FS_METADATA {
                    BasicInfo: FILE_BASIC_INFO { CreationTime: now, LastAccessTime: now, LastWriteTime: now, ChangeTime: now, FileAttributes: FILE_ATTRIBUTE_NORMAL.0 },
                    FileSize: cloud.bytes.len() as i64,
                },
                FileIdentity: id.as_ptr() as *const c_void,
                FileIdentityLength: id.len() as u32,
                Flags: CF_PLACEHOLDER_CREATE_FLAG_MARK_IN_SYNC,
                ..Default::default()
            }];
            CfCreatePlaceholders(&root, &mut made, CF_CREATE_FLAG_NONE, None).expect("make the placeholder");
            let online = Online { path: dir.path().join(name), cloud, key, root, _dir: dir };
            assert_ne!(online.attributes() & RECALL_ON_DATA_ACCESS, 0, "the file is online-only");
            online
        }
    }

    fn attributes(&self) -> u32 {
        std::fs::metadata(&self.path).unwrap().file_attributes()
    }

    fn fetches(&self) -> usize {
        self.cloud.fetches.load(Ordering::SeqCst)
    }
}

impl Drop for Online {
    fn drop(&mut self) {
        unsafe {
            let _ = CfDisconnectSyncRoot(self.key);
            let _ = CfUnregisterSyncRoot(&self.root);
        }
    }
}

/// A raw (TIFF) whose main image has only a DateTime.
fn raw() -> Vec<u8> {
    let mut t = b"II*\0".to_vec();
    t.extend(8u32.to_le_bytes());
    t.extend(1u16.to_le_bytes());
    t.extend(0x0132u16.to_le_bytes());
    t.extend(2u16.to_le_bytes());
    t.extend(20u32.to_le_bytes());
    t.extend(26u32.to_le_bytes());
    t.extend(0u32.to_le_bytes());
    t.extend(b"2019:08:03 10:20:30\0");
    t
}

fn when() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2019, 8, 3).unwrap().and_hms_opt(10, 20, 30).unwrap()
}

#[test]
fn an_online_only_file_gives_no_date_and_is_not_downloaded() {
    let online = Online::new("IMG_1.dng", raw());
    assert_eq!(gs_core::media_date::read(&online.path), None);
    assert_eq!(online.fetches(), 0, "reading the date asked for the file to be downloaded");
    assert_ne!(online.attributes() & RECALL_ON_DATA_ACCESS, 0, "it is still online-only");
    // The provider works: reading the file does download it, and its date can then be read.
    assert_eq!(std::fs::read(&online.path).unwrap(), raw());
    assert_eq!(online.fetches(), 1);
    assert_eq!(gs_core::media_date::read(&online.path), Some(when()));
}

#[test]
fn a_link_to_an_online_only_file_downloads_nothing() {
    let online = Online::new("IMG_1.dng", raw());
    let dir = tempfile::tempdir().unwrap();
    let link = dir.path().join("link.dng");
    std::os::windows::fs::symlink_file(&online.path, &link).expect("make a link (needs admin or Developer Mode)");
    assert_eq!(gs_core::media_date::read(&link), None);
    assert_eq!(online.fetches(), 0, "reading the date through a link asked for the file to be downloaded");
}

#[test]
fn a_file_marked_offline_gives_no_date() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("IMG_1.dng");
    std::fs::write(&p, raw()).unwrap();
    assert_eq!(gs_core::media_date::read(&p), Some(when()));
    unsafe { SetFileAttributesW(PCWSTR(wide(&p).as_ptr()), FILE_ATTRIBUTE_OFFLINE).unwrap() };
    assert_eq!(gs_core::media_date::read(&p), None);
}

#[test]
fn a_photo_preview_downloads_nothing() {
    preview_downloads_nothing("sample.jpg", Kind::Photo);
}

#[test]
fn a_video_preview_downloads_nothing() {
    preview_downloads_nothing("sample.mp4", Kind::Video);
}

fn preview_downloads_nothing(name: &str, kind: Kind) {
    let sample = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)).unwrap();
    let online = Online::new(name, sample);
    let asset = Asset {
        origin: Origin::File(online.path.clone()),
        filename: name.into(),
        relative: name.into(),
        kind,
        size: online.cloud.bytes.len() as u64,
        modified: Utc::now(),
        taken: None,
        location: None,
        description: None,
        favorite: false,
        albums: Vec::new(),
        sidecar: None,
        live_video: None,
        is_live_video: false,
        inside_date: None,
        duration_ms: None,
        archived: false,
    };
    let _ = gs_core::thumb::picture(&asset, None);
    assert_eq!(online.fetches(), 0, "the preview asked for the file to be downloaded");
}
