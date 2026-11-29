//! Folder → Immich → folder against the throwaway test server (`scripts/hosts.env`); skipped without it.

mod live_immich;

use gs_core::folder::{FolderDestination, FolderSource};
use gs_core::immich::Server;
use gs_core::immich_route::{ImmichDestination, ImmichSource};
use gs_core::state::{sha1_file, State};
use gs_core::transfer::{self, Job, Status};
use std::sync::{Arc, Mutex};

fn statuses(job: &Job) -> Vec<Status> {
    job.items.lock().unwrap().iter().map(|i| i.status.clone()).collect()
}

#[test]
fn a_folder_goes_up_once_and_comes_back_with_its_metadata() {
    let Some(t) = live_immich::test_server() else {
        eprintln!("no scripts/hosts.env: live test skipped");
        return;
    };
    let mut server = Server::connect(&t.url, false).unwrap();
    server.login(&t.email, &t.password).unwrap();
    let types = server.media_types().unwrap();

    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("src");
    std::fs::create_dir_all(src.join("Trip")).unwrap();
    live_immich::unique_jpeg(&src.join("Trip"), "beach.jpg");
    live_immich::unique_jpeg(&src, "plain.jpg");
    std::fs::write(
        src.join("Trip/beach.jpg.xmp"),
        "<x:xmpmeta><rdf:Description exif:GPSLatitude=\"9,56.000000N\" exif:GPSLongitude=\"84,5.000000W\" xmp:Rating=\"5\"><dc:description><rdf:Alt><rdf:li>Sunset</rdf:li></rdf:Alt></dc:description></rdf:Description></x:xmpmeta>",
    )
    .unwrap();
    let state = Arc::new(Mutex::new(State::load(&d.path().join("state.json")).unwrap()));

    // Up.
    let source: Arc<dyn transfer::Source> = Arc::new(FolderSource::new(&src, Some(types)));
    let dest: Arc<dyn transfer::Destination> = Arc::new(ImmichDestination { server: server.clone(), scratch: d.path().join("scratch") });
    let job = Job::new(transfer::plan(&*source).unwrap());
    assert_eq!(job.items.lock().unwrap().len(), 2);
    transfer::check(&job, &*source, &*dest, &state).unwrap();
    assert!(statuses(&job).iter().all(|s| *s == Status::Waiting));
    transfer::run(job.clone(), source.clone(), dest.clone(), state.clone(), d.path().join("scratch"));
    assert_eq!(statuses(&job), vec![Status::Done, Status::Done], "{:?}", statuses(&job));
    let beach_id = job.items.lock().unwrap().iter().find(|i| i.asset.filename == "beach.jpg").unwrap().sent_as.clone().unwrap();

    // Again: the server already has both.
    let again = Job::new(transfer::plan(&*source).unwrap());
    transfer::check(&again, &*source, &*dest, &state).unwrap();
    assert_eq!(statuses(&again), vec![Status::AlreadyThere, Status::AlreadyThere]);

    // The sidecar's favourite reached the server, put it in an album, then bring it back down.
    let album = server.create_album(&format!("GS route {}", std::process::id())).unwrap();
    server.add_to_album(&album, std::slice::from_ref(&beach_id)).unwrap();
    std::thread::sleep(std::time::Duration::from_secs(3)); // the server reads the sidecar in a background job
    let back: Arc<dyn transfer::Source> = Arc::new(ImmichSource::new(server.clone(), vec![album]));
    let out = d.path().join("out");
    let fdest: Arc<dyn transfer::Destination> = Arc::new(FolderDestination { root: out.clone() });
    let down = Job::new(transfer::plan(&*back).unwrap());
    {
        let items = down.items.lock().unwrap();
        assert_eq!(items.len(), 1);
        assert!(items[0].asset.favorite, "favourite from the sidecar");
        assert_eq!(items[0].asset.description.as_deref(), Some("Sunset"));
        let l = items[0].asset.location.unwrap();
        assert!((l.latitude - 9.9333).abs() < 0.01 && (l.longitude + 84.0833).abs() < 0.01, "{l:?}");
    }
    transfer::check(&down, &*back, &*fdest, &state).unwrap();
    transfer::run(down.clone(), back.clone(), fdest.clone(), state.clone(), d.path().join("scratch2"));
    assert_eq!(statuses(&down), vec![Status::Done]);
    let got = std::fs::read_dir(&out).unwrap().next().unwrap().unwrap().path();
    let file = got.join("beach.jpg");
    assert_eq!(sha1_file(&file).unwrap(), sha1_file(&src.join("Trip/beach.jpg")).unwrap(), "same bytes");
    let xmp = std::fs::read_to_string(got.join("beach.jpg.xmp")).unwrap();
    assert!(xmp.contains("Sunset") && xmp.contains("xmp:Rating=\"5\""));

    // And down again: already there.
    let again_down = Job::new(transfer::plan(&*back).unwrap());
    transfer::check(&again_down, &*back, &*fdest, &state).unwrap();
    assert_eq!(statuses(&again_down), vec![Status::AlreadyThere]);
}

#[test]
fn a_takeout_zip_reaches_immich_with_its_album_date_place_and_favourite() {
    let Some(t) = live_immich::test_server() else {
        eprintln!("no scripts/hosts.env: live test skipped");
        return;
    };
    use std::io::Write;
    let mut server = Server::connect(&t.url, false).unwrap();
    server.login(&t.email, &t.password).unwrap();
    let d = tempfile::tempdir().unwrap();
    let photo = live_immich::unique_jpeg(d.path(), "PXL_0001.jpg");
    let album = format!("GS Takeout {}", std::process::id());
    let json = r#"{"title":"PXL_0001.jpg","description":"Garden","photoTakenTime":{"timestamp":"1564827630"},"geoDataExif":{"latitude":9.9333,"longitude":-84.0833},"favorited":true}"#;
    let zip_path = d.path().join("takeout-20261128T000000Z-001.zip");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
    let opts = zip::write::SimpleFileOptions::default();
    for (name, bytes) in [
        (format!("Takeout/Google Photos/{album}/PXL_0001.jpg"), std::fs::read(&photo).unwrap()),
        (format!("Takeout/Google Photos/{album}/PXL_0001.jpg.supplemental-metadata.json"), json.as_bytes().to_vec()),
        (format!("Takeout/Google Photos/{album}/metadata.json"), format!(r#"{{"title":"{album}"}}"#).into_bytes()),
    ] {
        z.start_file(name, opts).unwrap();
        z.write_all(&bytes).unwrap();
    }
    z.finish().unwrap();

    let state = Arc::new(Mutex::new(State::load(&d.path().join("state.json")).unwrap()));
    let source: Arc<dyn transfer::Source> = Arc::new(gs_core::takeout::TakeoutSource::new(vec![zip_path], Some(server.media_types().unwrap())));
    let dest: Arc<dyn transfer::Destination> = Arc::new(ImmichDestination { server: server.clone(), scratch: d.path().join("sidecars") });
    let job = Job::new(transfer::plan(&*source).unwrap());
    transfer::check(&job, &*source, &*dest, &state).unwrap();
    transfer::run(job.clone(), source.clone(), dest.clone(), state.clone(), d.path().join("scratch"));
    assert_eq!(statuses(&job), vec![Status::Done], "{:?}", job.error.lock().unwrap());
    assert!(!d.path().join("scratch").exists(), "the pulled-out copy is gone");

    // The album was made by name and holds the photo, with the JSON's details.
    std::thread::sleep(std::time::Duration::from_secs(3)); // the server reads the sidecar in a background job
    let id = server.albums().unwrap().into_iter().find(|a| a.name == album).expect("album made").id;
    let got = server.assets(Some(&id)).unwrap();
    assert_eq!(got.len(), 1);
    let a = &got[0];
    assert!(a.favorite, "favourite");
    assert_eq!(a.taken.timestamp(), 1564827630, "date from the JSON");
    assert_eq!(a.description.as_deref(), Some("Garden"));
    let l = a.location.expect("place from the JSON, through the sidecar");
    assert!((l.latitude - 9.9333).abs() < 0.01 && (l.longitude + 84.0833).abs() < 0.01, "{l:?}");
}

#[test]
fn apples_export_reaches_immich_with_its_album_favourite_and_hidden_photo_once() {
    let Some(t) = live_immich::test_server() else {
        eprintln!("no scripts/hosts.env: live test skipped");
        return;
    };
    use std::io::Write;
    let mut server = Server::connect(&t.url, false).unwrap();
    server.login(&t.email, &t.password).unwrap();
    let d = tempfile::tempdir().unwrap();
    let liked = live_immich::unique_jpeg(d.path(), "IMG_0001.JPG");
    let hidden = live_immich::unique_jpeg(d.path(), "IMG_0002.JPG");
    let album = format!("GS Apple {}", std::process::id());
    let part = "iCloud Photos Part 1 of 1";
    let details = "imgName,fileChecksum,favorite,hidden,deleted,originalCreationDate,viewCount,importDate\n\
        IMG_0001.JPG,x,yes,no,no,Saturday June 4,2022 12:11 PM GMT,0,Saturday June 4,2022 12:11 PM GMT\n\
        IMG_0002.JPG,y,no,yes,no,Monday December 25,2023 7:05 AM GMT,0,Monday December 25,2023 7:05 AM GMT\n";
    let zip_path = d.path().join(format!("{part}.zip"));
    let mut z = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
    let opts = zip::write::SimpleFileOptions::default();
    for (name, bytes) in [
        (format!("{part}/Photos/IMG_0001.JPG"), std::fs::read(&liked).unwrap()),
        (format!("{part}/Photos/IMG_0002.JPG"), std::fs::read(&hidden).unwrap()),
        (format!("{part}/Photos/Photo Details.csv"), details.as_bytes().to_vec()),
        (format!("{part}/Albums/{album}.csv"), b"Images\nIMG_0001.JPG\n".to_vec()),
    ] {
        z.start_file(name, opts).unwrap();
        z.write_all(&bytes).unwrap();
    }
    z.finish().unwrap();

    let state = Arc::new(Mutex::new(State::load(&d.path().join("state.json")).unwrap()));
    let place = gs_core::route::Place::parse(&format!("apple-export:{}", zip_path.display())).unwrap();
    let source = gs_core::route::source(&place, Some(&server)).unwrap();
    let dest: Arc<dyn transfer::Destination> = Arc::new(ImmichDestination { server: server.clone(), scratch: d.path().join("sidecars") });
    let job = Job::new(transfer::plan(&*source).unwrap());
    transfer::check(&job, &*source, &*dest, &state).unwrap();
    transfer::run(job.clone(), source.clone(), dest.clone(), state.clone(), d.path().join("scratch"));
    assert_eq!(statuses(&job), vec![Status::Done, Status::Done], "{:?}", job.error.lock().unwrap());

    // Again: the server says it has both (the receiving end decides).
    let again = Job::new(transfer::plan(&*source).unwrap());
    transfer::check(&again, &*source, &*dest, &state).unwrap();
    assert_eq!(statuses(&again), vec![Status::AlreadyThere, Status::AlreadyThere]);

    std::thread::sleep(std::time::Duration::from_secs(3)); // the server reads the sidecar in a background job
    let id = server.albums().unwrap().into_iter().find(|a| a.name == album).expect("album made from Albums/*.csv").id;
    let got = server.assets(Some(&id)).unwrap();
    assert_eq!(got.len(), 1, "only the photo the album's CSV names");
    assert!(got[0].favorite, "favourite from Photo Details.csv");
    // The fixture photo has no date of its own, so the export's creation date stands in for it.
    assert_eq!(got[0].taken.to_rfc3339(), "2022-06-04T12:11:00+00:00");
    let all = server.assets(None).unwrap();
    let h = all.iter().find(|a| Some(a.id.as_str()) == again.items.lock().unwrap().iter().find(|i| i.asset.filename == "IMG_0002.JPG").and_then(|i| i.sent_as.as_deref())).expect("hidden photo on the server");
    assert!(h.archived, "hidden in Photos is archived in Immich");
}

/// Like iCloud Photos: a source that can't hash before sending, so only the server's "duplicate" answer can tell.
struct NoHash(FolderSource);

impl transfer::Source for NoHash {
    fn describe(&self) -> String {
        self.0.describe()
    }
    fn list(&self) -> Result<Vec<gs_core::asset::Asset>, String> {
        self.0.list()
    }
    fn sha1(&self, _: &gs_core::asset::Asset, _: &Mutex<State>) -> Option<String> {
        None
    }
    fn fetch(&self, a: &gs_core::asset::Asset, scratch: &std::path::Path, p: &Arc<std::sync::atomic::AtomicU64>) -> Result<std::path::PathBuf, String> {
        self.0.fetch(a, scratch, p)
    }
}

/// Bug: from iCloud Photos nothing was ever "Already there": the server's "duplicate" answer was counted as Done.
#[test]
fn a_file_the_server_already_has_is_already_there_even_unhashed() {
    let Some(t) = live_immich::test_server() else {
        eprintln!("no scripts/hosts.env: live test skipped");
        return;
    };
    let mut server = Server::connect(&t.url, false).unwrap();
    server.login(&t.email, &t.password).unwrap();
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("src");
    std::fs::create_dir_all(&src).unwrap();
    live_immich::unique_jpeg(&src, "twice.jpg");
    let source: Arc<dyn transfer::Source> = Arc::new(NoHash(FolderSource::new(&src, Some(server.media_types().unwrap()))));
    let dest: Arc<dyn transfer::Destination> = Arc::new(ImmichDestination { server: server.clone(), scratch: d.path().join("scratch") });
    let mut ids = Vec::new();
    for (round, want) in [Status::Done, Status::AlreadyThere].into_iter().enumerate() {
        let state = Arc::new(Mutex::new(State::load(&d.path().join(format!("state{round}.json"))).unwrap()));
        let job = Job::new(transfer::plan(&*source).unwrap());
        transfer::check(&job, &*source, &*dest, &state).unwrap();
        transfer::run(job.clone(), source.clone(), dest.clone(), state, d.path().join("scratch"));
        assert_eq!(statuses(&job), vec![want], "round {round}");
        ids.push(job.items.lock().unwrap()[0].sent_as.clone().unwrap());
    }
    assert_eq!(ids[0], ids[1], "the copy the server already had");
}

/// Windows: iCloud Photos is the iCloud for Windows Photos folder, both ways, through the same places the window and
/// the command line use. The user folder is a test one, never the real one.
#[cfg(windows)]
#[test]
fn icloud_for_windows_folder_to_immich_and_back() {
    use gs_core::route::{self, Place};
    let d = tempfile::tempdir().unwrap();
    std::env::set_var("USERPROFILE", d.path());
    let scratch = d.path().join("scratch");
    // Not set up yet: said plainly.
    let err = route::destination(&Place::Photos(false), None, None, &scratch).err().unwrap();
    assert!(err.contains("iCloud for Windows isn't set up"), "{err}");
    let Some(t) = live_immich::test_server() else {
        eprintln!("no scripts/hosts.env: live test skipped");
        return;
    };
    let mut server = Server::connect(&t.url, false).unwrap();
    server.login(&t.email, &t.password).unwrap();
    let icloud = gs_core::icloud_folder::photos_folder(d.path());
    std::fs::create_dir_all(&icloud).unwrap();
    live_immich::unique_jpeg(&icloud, "IMG_0001.jpg");
    let state = Arc::new(Mutex::new(State::load(&d.path().join("state.json")).unwrap()));

    // iCloud → Immich.
    let source = route::source(&Place::Photos(false), Some(&server)).unwrap();
    let dest = route::destination(&Place::Immich(vec![]), Some(&server), None, &scratch).unwrap();
    let job = Job::new(transfer::plan(&*source).unwrap());
    transfer::check(&job, &*source, &*dest, &state).unwrap();
    transfer::run(job.clone(), source.clone(), dest.clone(), state.clone(), scratch.clone());
    assert_eq!(statuses(&job), vec![Status::Done], "{:?}", statuses(&job));
    let id = job.items.lock().unwrap()[0].sent_as.clone().unwrap();

    // Immich → iCloud: into an album, then down into the folder with no sidecar or album subfolder.
    let album = format!("GS iCloud {}", std::process::id());
    let album_id = server.create_album(&album).unwrap();
    server.add_to_album(&album_id, std::slice::from_ref(&id)).unwrap();
    std::fs::remove_dir_all(&icloud).unwrap();
    std::fs::create_dir_all(&icloud).unwrap();
    let back = route::source(&Place::Immich(vec![album]), Some(&server)).unwrap();
    let to_icloud = route::destination(&Place::Photos(false), Some(&server), None, &scratch).unwrap();
    let down = Job::new(transfer::plan(&*back).unwrap());
    transfer::check(&down, &*back, &*to_icloud, &state).unwrap();
    transfer::run(down.clone(), back.clone(), to_icloud.clone(), state.clone(), scratch.clone());
    assert_eq!(statuses(&down), vec![Status::Done], "{:?}", statuses(&down));
    let names: Vec<String> = std::fs::read_dir(&icloud).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into()).collect();
    assert_eq!(names, ["IMG_0001.jpg"]);

    // Again: the app's record says it is still in the folder.
    let again = Job::new(transfer::plan(&*back).unwrap());
    transfer::check(&again, &*back, &*to_icloud, &state).unwrap();
    assert_eq!(statuses(&again), vec![Status::AlreadyThere]);
}
