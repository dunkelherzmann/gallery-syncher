//! Automatic albums from time and place alone (SPECIFICATION section 7): trips and events, found by our own code in
//! what is on the Immich server. Home is the city where most of the library was taken; a run of days away from it is
//! a trip ("Lisbon, May 2024"), and a busy day at home is an event ("3 Aug 2019, San José"). City and country come
//! from Immich, which reverse-geocodes each photo.

use chrono::{Datelike, NaiveDate, NaiveDateTime};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

/// What the grouping needs of each photo or video.
#[derive(Clone, Debug, PartialEq)]
pub struct Photo {
    pub id: String,
    /// The capture time on the camera's own clock, so a day is the day where it was taken.
    pub local: NaiveDateTime,
    pub city: Option<String>,
    pub country: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Kind {
    Trip,
    Event,
}

/// A suggested album.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Suggestion {
    pub kind: Kind,
    pub name: String,
    pub ids: Vec<String>,
    pub first: NaiveDate,
    pub last: NaiveDate,
}

/// The description every album the app makes carries, so later runs know it and leave the user's albums alone.
pub const MARK: &str = "Made by Gallery Syncher";

/// A trip needs this many photos; an event this many in a day, and three times a usual day's count.
const TRIP_MIN: usize = 10;
const EVENT_MIN: usize = 20;
/// Days away may be this many days apart and still be one trip (a quiet day in between).
const TRIP_GAP: i64 = 2;

fn most<'a>(names: impl Iterator<Item = &'a str>) -> Option<(&'a str, usize, usize)> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    let mut order: Vec<&str> = Vec::new();
    let mut total = 0;
    for n in names {
        total += 1;
        let c = counts.entry(n).or_insert(0);
        if *c == 0 {
            order.push(n);
        }
        *c += 1;
    }
    // The most common; on a tie, the one seen first.
    let mut best: Option<&str> = None;
    for n in order {
        if best.is_none_or(|b| counts[n] > counts[b]) {
            best = Some(n);
        }
    }
    best.map(|n| (n, counts[n], total))
}

fn month_year(d: NaiveDate) -> String {
    d.format("%B %Y").to_string()
}

/// Finds trips and events, oldest first.
pub fn suggest(photos: &[Photo]) -> Vec<Suggestion> {
    let home = most(photos.iter().filter_map(|p| p.city.as_deref())).map(|(c, _, _)| c.to_string());
    let mut days: BTreeMap<NaiveDate, Vec<&Photo>> = BTreeMap::new();
    for p in photos {
        days.entry(p.local.date()).or_default().push(p);
    }
    // A day is away when most of its placed photos are outside the home city; unknown when none is placed.
    let away = |ps: &[&Photo]| -> Option<bool> {
        let placed: Vec<&str> = ps.iter().filter_map(|p| p.city.as_deref()).collect();
        if placed.is_empty() {
            return None;
        }
        let out = placed.iter().filter(|c| Some(**c) != home.as_deref()).count();
        Some(out * 2 > placed.len())
    };
    let mut out = Vec::new();
    let mut in_trip: std::collections::HashSet<NaiveDate> = Default::default();
    let dates: Vec<NaiveDate> = days.keys().copied().collect();
    let mut i = 0;
    while i < dates.len() {
        if away(&days[&dates[i]]) != Some(true) {
            i += 1;
            continue;
        }
        // Extend over away days and unknown days, as long as away days are at most TRIP_GAP apart.
        let mut last_away = i;
        let mut j = i + 1;
        while j < dates.len() && (dates[j] - dates[last_away]).num_days() <= TRIP_GAP {
            match away(&days[&dates[j]]) {
                Some(true) => last_away = j,
                Some(false) => break,
                None => {}
            }
            j += 1;
        }
        let span = &dates[i..=last_away];
        let ps: Vec<&Photo> = span.iter().flat_map(|d| days[d].iter().copied()).collect();
        if ps.len() >= TRIP_MIN {
            let cities = ps.iter().filter_map(|p| p.city.as_deref()).filter(|c| Some(*c) != home.as_deref());
            let place = match most(cities) {
                Some((city, n, total)) if n * 2 >= total => city.to_string(),
                _ => most(ps.iter().filter_map(|p| p.country.as_deref())).map(|(c, _, _)| c.to_string()).unwrap_or_else(|| "Trip".into()),
            };
            out.push(Suggestion {
                kind: Kind::Trip,
                name: format!("{place}, {}", month_year(span[0])),
                ids: ps.iter().map(|p| p.id.clone()).collect(),
                first: span[0],
                last: *span.last().unwrap(),
            });
            in_trip.extend(span.iter().copied());
        }
        i = last_away + 1;
    }
    // Events: busy days at home, well above a usual day.
    let mut counts: Vec<usize> = days.values().map(Vec::len).collect();
    counts.sort_unstable();
    let usual = counts.get(counts.len() / 2).copied().unwrap_or(0);
    for (d, ps) in &days {
        if in_trip.contains(d) || ps.len() < EVENT_MIN.max(usual * 3) {
            continue;
        }
        let place = most(ps.iter().filter_map(|p| p.city.as_deref())).map(|(c, _, _)| c.to_string());
        let date = format!("{} {} {}", d.day(), d.format("%b"), d.year());
        out.push(Suggestion {
            kind: Kind::Event,
            name: match place {
                Some(p) => format!("{date}, {p}"),
                None => date,
            },
            ids: ps.iter().map(|p| p.id.clone()).collect(),
            first: *d,
            last: *d,
        });
    }
    out.sort_by_key(|s| s.first);
    out
}

/// A suggestion against what the server already has.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Planned {
    #[serde(flatten)]
    pub suggestion: Suggestion,
    /// An album the app made before under this name: new photos go into it.
    pub existing: Option<String>,
    /// Photos not yet in that album (all of them for a new album).
    pub new_photos: usize,
}

/// The server's photos as the grouping needs them (the hidden half of Live Photos left out).
pub fn photos_of(assets: &[crate::immich::RemoteAsset]) -> Vec<Photo> {
    assets
        .iter()
        .filter(|a| !a.hidden)
        .map(|a| Photo { id: a.id.clone(), local: a.local.unwrap_or(a.taken.naive_utc()), city: a.city.clone(), country: a.country.clone() })
        .collect()
}

/// What would be made on the server: the suggestions, less the ones turned down and the names the user's own
/// albums already have; a name the app used before adds to that album.
pub fn plan(server: &crate::immich::Server, state: &crate::state::State) -> Result<Vec<Planned>, String> {
    let key = format!("immich:{}", server.api);
    let albums = server.albums()?;
    let suggestions = suggest(&photos_of(&server.assets(None)?));
    let mut out = Vec::new();
    for s in suggestions {
        if state.declined(&key, &s.name) {
            continue;
        }
        match albums.iter().find(|a| a.name == s.name) {
            // The user's own album: never touched.
            Some(a) if a.description != MARK => continue,
            Some(a) => {
                let have: std::collections::HashSet<String> = server.assets(Some(&a.id))?.into_iter().map(|r| r.id).collect();
                let new_photos = s.ids.iter().filter(|id| !have.contains(*id)).count();
                if new_photos > 0 {
                    out.push(Planned { existing: Some(a.id.clone()), new_photos, suggestion: s });
                }
            }
            None => out.push(Planned { existing: None, new_photos: s.ids.len(), suggestion: s }),
        }
    }
    Ok(out)
}

/// Makes the planned albums (or adds to the ones made before), each marked with `MARK`. Returns the album ids.
pub fn create(server: &crate::immich::Server, planned: &[Planned]) -> Result<Vec<String>, String> {
    let mut ids = Vec::new();
    for p in planned {
        let id = match &p.existing {
            Some(id) => id.clone(),
            None => server.create_album_described(&p.suggestion.name, MARK)?,
        };
        server.add_to_album(&id, &p.suggestion.ids)?;
        ids.push(id);
    }
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(id: usize, day: &str, hour: u32, city: Option<&str>, country: &str) -> Photo {
        let d = NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap();
        Photo { id: format!("p{id}"), local: d.and_hms_opt(hour, 0, 0).unwrap(), city: city.map(String::from), country: Some(country.into()) }
    }

    /// A library at home in San José, a trip to Lisbon with a quiet unplaced day, and a party at home.
    fn library() -> Vec<Photo> {
        let mut v = Vec::new();
        let mut n = 0;
        let mut add = |day: &str, count: usize, city: Option<&str>, country: &str| {
            for k in 0..count {
                v.push(at(n, day, 8 + (k % 12) as u32, city, country));
                n += 1;
            }
        };
        for d in 1..=20 {
            add(&format!("2024-04-{d:02}"), 3, Some("San José"), "Costa Rica");
        }
        add("2024-05-02", 6, Some("Lisbon"), "Portugal");
        add("2024-05-03", 2, None, "Portugal");
        add("2024-05-04", 5, Some("Lisbon"), "Portugal");
        add("2024-05-05", 4, Some("Sintra"), "Portugal");
        add("2024-06-08", 40, Some("San José"), "Costa Rica");
        v
    }

    #[test]
    fn a_run_of_days_away_is_one_trip_named_after_its_city() {
        let s = suggest(&library());
        let trip = s.iter().find(|s| s.kind == Kind::Trip).expect("a trip");
        assert_eq!(trip.name, "Lisbon, May 2024");
        assert_eq!(trip.ids.len(), 17, "the unplaced day in between is part of it");
        assert_eq!((trip.first.to_string(), trip.last.to_string()), ("2024-05-02".into(), "2024-05-05".into()));
    }

    #[test]
    fn a_busy_day_at_home_is_an_event_and_ordinary_days_are_not() {
        let s = suggest(&library());
        let events: Vec<&Suggestion> = s.iter().filter(|s| s.kind == Kind::Event).collect();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].name, "8 Jun 2024, San José");
        assert_eq!(events[0].ids.len(), 40);
        assert_eq!(s.iter().map(|s| s.kind).collect::<Vec<_>>(), [Kind::Trip, Kind::Event], "oldest first");
    }

    #[test]
    fn a_trip_across_several_cities_is_named_after_the_country() {
        let mut v = library();
        v.retain(|p| p.local.date().month() != 5);
        for (k, city) in ["Porto", "Lisbon", "Faro", "Évora", "Braga", "Coimbra", "Aveiro", "Lagos", "Tavira", "Sines", "Óbidos", "Nazaré"].iter().enumerate() {
            v.push(at(1000 + k, &format!("2024-07-{:02}", 1 + k / 4), 10, Some(city), "Portugal"));
        }
        let trip = suggest(&v).into_iter().find(|s| s.kind == Kind::Trip).unwrap();
        assert_eq!(trip.name, "Portugal, July 2024");
    }

    #[test]
    fn too_few_photos_away_make_no_trip_and_an_empty_library_makes_nothing() {
        let mut v = library();
        v.retain(|p| p.local.date().month() != 5);
        v.push(at(999, "2024-05-02", 9, Some("Lisbon"), "Portugal"));
        assert!(suggest(&v).iter().all(|s| s.kind != Kind::Trip));
        assert!(suggest(&[]).is_empty());
    }
}
