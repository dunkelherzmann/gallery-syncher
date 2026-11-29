//! Automatic albums against the throwaway test server (`scripts/hosts.env`); skipped without it. Photos placed in
//! San José (home) and Lisbon (a trip) in a year of this run's own, so earlier runs don't get in the way.

mod live_immich;

use chrono::{TimeZone, Utc};
use gs_core::albums::{self, Kind, MARK};
use gs_core::asset::{Asset, Location, Origin};
use gs_core::immich::Server;
use gs_core::state::State;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn upload(server: &Server, dir: &std::path::Path, name: &str, when: chrono::DateTime<Utc>, place: Location) -> String {
    let path = live_immich::unique_jpeg(dir, name);
    let asset = Asset {
        origin: Origin::File(path.clone()),
        filename: name.into(),
        relative: name.into(),
        kind: gs_core::asset::Kind::Photo,
        size: std::fs::metadata(&path).unwrap().len(),
        modified: when,
        taken: Some(when),
        location: Some(place),
        description: None,
        favorite: false,
        albums: vec![],
        sidecar: None,
        live_video: None,
        is_live_video: false,
        inside_date: None,
        duration_ms: None,
        archived: false,
    };
    let dest = gs_core::immich_route::ImmichDestination { server: server.clone(), scratch: dir.join("sidecars") };
    use gs_core::transfer::Destination;
    dest.put(&asset, &path, None, &Arc::new(AtomicU64::new(0))).unwrap().id
}

#[test]
fn a_trip_away_from_home_becomes_one_marked_album() {
    let Some(t) = live_immich::test_server() else {
        eprintln!("no scripts/hosts.env: live test skipped");
        return;
    };
    let mut server = Server::connect(&t.url, false).unwrap();
    server.login(&t.email, &t.password).unwrap();
    let d = tempfile::tempdir().unwrap();
    // A year no earlier run left photos in: the test server keeps every run's uploads, and a year shared with an
    // earlier run would put its Lisbon photos into this trip too.
    use chrono::Datelike;
    let used: std::collections::HashSet<i32> = server.assets(None).unwrap().iter().map(|a| a.taken.year()).collect();
    let year = (2100..2900).find(|y| !used.contains(y)).expect("a free year on the test server");
    let san_jose = Location { latitude: 9.9333, longitude: -84.0833 };
    let lisbon = Location { latitude: 38.7223, longitude: -9.1393 };
    let mut ids = Vec::new();
    for day in 1..=20 {
        ids.push(upload(&server, d.path(), &format!("home-{day}.jpg"), Utc.with_ymd_and_hms(year, 4, day, 10, 0, 0).unwrap(), san_jose));
    }
    let mut trip = Vec::new();
    for (k, day) in [2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4].iter().enumerate() {
        trip.push(upload(&server, d.path(), &format!("lisbon-{k}.jpg"), Utc.with_ymd_and_hms(year, 5, *day, 9 + k as u32, 0, 0).unwrap(), lisbon));
    }
    ids.extend(trip.iter().cloned());

    // Immich reads the places in a background job: wait until all of ours have a city.
    let start = Instant::now();
    loop {
        let have = server.assets(None).unwrap().into_iter().filter(|a| ids.contains(&a.id) && a.city.is_some()).count();
        if have == ids.len() {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(120), "Immich placed only {have} of {} photos", ids.len());
        std::thread::sleep(Duration::from_secs(2));
    }

    let state = State::load(&d.path().join("state.json")).unwrap();
    let plan = albums::plan(&server, &state).unwrap();
    let name = format!("Lisbon, May {year}");
    let lisbon_trip = plan.iter().find(|p| p.suggestion.name == name).unwrap_or_else(|| panic!("{name} not offered: {:?}", plan.iter().map(|p| &p.suggestion.name).collect::<Vec<_>>()));
    assert_eq!(lisbon_trip.suggestion.kind, Kind::Trip);
    let mut got = lisbon_trip.suggestion.ids.clone();
    got.sort();
    let mut want = trip.clone();
    want.sort();
    assert_eq!(got, want, "exactly the trip's photos");

    let made = albums::create(&server, std::slice::from_ref(lisbon_trip)).unwrap();
    let album = server.albums().unwrap().into_iter().find(|a| a.id == made[0]).unwrap();
    assert_eq!((album.name.as_str(), album.description.as_str(), album.count), (name.as_str(), MARK, 12));

    // Made once: not offered again, as nothing new is there.
    let again = albums::plan(&server, &state).unwrap();
    assert!(again.iter().all(|p| p.suggestion.name != name));
}
