//! Which Google Takeout JSON file belongs to which photo or video, by our own rules (SPECIFICATION 3.4; the edge
//! cases are in the survey, `.investigation/survey/google-tools.md`). Written from Takeout's documented behaviour;
//! no other tool's code is used.
//!
//! The rules run in order over one folder. A file takes the first rule that gives it exactly one JSON file; when a
//! rule gives a file several JSON files, or gives one JSON file several files, those files get none and are listed
//! for the user. Live Photo and motion videos, and edited copies, then borrow the JSON of their still or original.

use unicode_normalization::UnicodeNormalization;

/// How far a match can be trusted. A loose match (a video using its still's JSON) gives the date but not the
/// location, because the JSON may describe a different moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    Own,
    Loose,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The JSON file's index in the folder's list.
    Matched { json: usize, trust: Trust, rule: &'static str },
    /// Several JSON files could be this file's, or this file is one of several a JSON file could be.
    Ambiguous,
    NoMatch,
}

/// A JSON file in the folder: its file name and the `title` inside it (the photo's original name).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Json {
    pub name: String,
    pub title: Option<String>,
}

/// Names compared as macOS and Windows would find them equal: NFC and case-folded.
pub fn fold(s: &str) -> String {
    s.nfc().collect::<String>().to_lowercase()
}

fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

/// `IMG(2)` → (`IMG`, 2): the last `(N)` at the end of a stem, the duplicate index Takeout adds.
fn split_index(stem: &str) -> (&str, Option<u32>) {
    if let Some(open) = stem.strip_suffix(')').and_then(|s| s.rfind('(')) {
        let digits = &stem[open + 1..stem.len() - 1];
        if !digits.is_empty() && digits.len() <= 4 && digits.bytes().all(|b| b.is_ascii_digit()) {
            return (&stem[..open], digits.parse().ok());
        }
    }
    (stem, None)
}

const INFIX: &str = ".supplemental-metadata";

/// A JSON file's name read as (the media name it points to, its duplicate index). Handles `IMG.jpg.json`,
/// `IMG.jpg.supplemental-metadata.json`, the infix cut short (`IMG.jpg.suppl.json`), and the index after the
/// infix, before it, or with no infix (`IMG.jpg(1).json`).
pub fn json_target(json_name: &str) -> Option<(String, Option<u32>)> {
    let lower = json_name.to_lowercase();
    let mut r = json_name[..lower.strip_suffix(".json")?.len()].to_string();
    let mut n = None;
    let (rest, i) = split_index(&r);
    if i.is_some() {
        n = i;
        r = rest.to_string();
    }
    if let Some(dot) = r.rfind('.') {
        let tail = r[dot..].to_lowercase();
        if dot > 0 && INFIX.starts_with(&tail) && (tail.len() >= 2 || tail == ".") && !is_media_ext(&tail) {
            r.truncate(dot);
        }
    }
    if n.is_none() {
        let (rest, i) = split_index(&r);
        if i.is_some() {
            n = i;
            r = rest.to_string();
        }
    }
    Some((r, n))
}

fn is_media_ext(ext: &str) -> bool {
    crate::asset::PHOTO_EXTENSIONS.contains(&ext) || crate::asset::VIDEO_EXTENSIONS.contains(&ext)
}

/// The names a media file could be listed under in a JSON file: its own name, and with its duplicate index taken
/// out (`IMG(1).jpg` → `IMG.jpg`, 1).
fn media_keys(name: &str) -> Vec<(String, Option<u32>)> {
    let (stem, ext) = split_ext(name);
    let mut keys = vec![(name.to_string(), None)];
    let (base, n) = split_index(stem);
    if n.is_some() {
        keys.push((format!("{base}{ext}"), n));
    }
    keys
}

/// The JSON's title with its duplicate index put back the way the media file carries it.
fn title_key(j: &Json) -> Option<String> {
    let t = j.title.as_ref()?;
    let n = json_target(&j.name).and_then(|(_, n)| n);
    Some(match n {
        Some(n) => {
            let (stem, ext) = split_ext(t);
            format!("{stem}({n}){ext}")
        }
        None => t.clone(),
    })
}

/// Name lengths (in characters) Takeout cuts names to so the JSON file's name fits.
const CUT_LENGTHS: [usize; 4] = [46, 47, 50, 51];

fn rule(media: &str, j: &Json, which: usize) -> bool {
    match which {
        // The exact name: `IMG.jpg` and `IMG.jpg.json`.
        0 => j.name == format!("{media}.json"),
        // The JSON's own name with the infix and the duplicate index read out of it.
        1 => json_target(&j.name).is_some_and(|t| media_keys(media).contains(&t)),
        // The title inside the JSON.
        2 => title_key(j).is_some_and(|t| t == media),
        // The same two, NFC-normalised and case-folded.
        3 => {
            let fm: Vec<(String, Option<u32>)> = media_keys(media).into_iter().map(|(k, n)| (fold(&k), n)).collect();
            json_target(&j.name).is_some_and(|(t, n)| fm.contains(&(fold(&t), n))) || title_key(j).is_some_and(|t| fold(&t) == fold(media))
        }
        // The media name cut short to fit the JSON file's name.
        4 => json_target(&j.name).is_some_and(|(t, n)| {
            let t = fold(&t);
            let len = t.chars().count();
            CUT_LENGTHS.contains(&len)
                && media_keys(media).into_iter().any(|(k, kn)| kn == n && {
                    let k = fold(&k);
                    k.chars().count() > len && k.chars().take(len).collect::<String>() == t
                })
        }),
        _ => false,
    }
}

const RULE_NAMES: [&str; 5] = ["exact name", "JSON name", "title", "names folded", "name cut short"];

/// Localised words Takeout puts after `-` for an edited copy (`IMG_1-edited.jpg`).
const EDITED: [&str; 18] = [
    "edited", "editado", "editada", "modifié", "modifiée", "modifie", "bearbeitet", "bewerkt", "modificato", "modificata",
    "redigerad", "redigeret", "redigert", "muokattu", "edytowane", "upraveno", "szerkesztett", "editat",
];

/// For an edited copy, the original's stem: `IMG_1-edited(1)` → `IMG_1`. The word may itself be cut short.
fn edited_original(stem: &str) -> Option<String> {
    let (stem, _) = split_index(stem);
    let dash = stem.rfind('-')?;
    let word = fold(&stem[dash + 1..]);
    (dash > 0 && word.chars().count() >= 2 && EDITED.iter().any(|e| e.starts_with(&word))).then(|| stem[..dash].to_string())
}

fn is_video_name(name: &str) -> bool {
    let (_, ext) = split_ext(name);
    let ext = ext.to_lowercase();
    crate::asset::VIDEO_EXTENSIONS.contains(&ext.as_str()) || ext == ".mp" || ext == ".mv" || ext.starts_with(".mp~")
}

/// Matches one folder's media files (by name) to its JSON files.
pub fn match_folder(media: &[String], jsons: &[Json]) -> Vec<Outcome> {
    let mut out = vec![Outcome::NoMatch; media.len()];
    let mut json_used = vec![false; jsons.len()];
    for (which, rule_name) in RULE_NAMES.iter().enumerate() {
        let open: Vec<usize> = (0..media.len()).filter(|&m| out[m] == Outcome::NoMatch).collect();
        let mut per_media: Vec<(usize, Vec<usize>)> = Vec::new();
        let mut per_json = vec![0usize; jsons.len()];
        for &m in &open {
            let hits: Vec<usize> = (0..jsons.len()).filter(|&j| !json_used[j] && rule(&media[m], &jsons[j], which)).collect();
            for &j in &hits {
                per_json[j] += 1;
            }
            if !hits.is_empty() {
                per_media.push((m, hits));
            }
        }
        for (m, hits) in per_media {
            if hits.len() == 1 && per_json[hits[0]] == 1 {
                out[m] = Outcome::Matched { json: hits[0], trust: Trust::Own, rule: rule_name };
            } else {
                out[m] = Outcome::Ambiguous;
            }
        }
        for o in &out {
            if let Outcome::Matched { json, .. } = o {
                json_used[*json] = true;
            }
        }
    }
    // Edited copies share their original's JSON, whole (they are the same photo).
    for m in 0..media.len() {
        if out[m] != Outcome::NoMatch {
            continue;
        }
        let (stem, ext) = split_ext(&media[m]);
        let Some(original) = edited_original(stem) else { continue };
        let by_file = (0..media.len()).find(|&o| o != m && fold(split_ext(&media[o]).0) == fold(&original)).and_then(|o| match out[o] {
            Outcome::Matched { json, .. } => Some(json),
            _ => None,
        });
        let by_json = || {
            let want = fold(&format!("{original}{ext}"));
            let hits: Vec<usize> = (0..jsons.len()).filter(|&j| json_target(&jsons[j].name).is_some_and(|(t, n)| n.is_none() && fold(&t) == want)).collect();
            (hits.len() == 1).then(|| hits[0])
        };
        if let Some(json) = by_file.or_else(by_json) {
            out[m] = Outcome::Matched { json, trust: Trust::Own, rule: "edited copy" };
        }
    }
    // A Live Photo or motion video with no JSON of its own takes its still's, loosely.
    for m in 0..media.len() {
        if out[m] != Outcome::NoMatch || !is_video_name(&media[m]) {
            continue;
        }
        let (stem, _) = split_ext(&media[m]);
        let (vs, vf) = (fold(stem), fold(&media[m]));
        let stills: Vec<usize> = (0..media.len())
            .filter(|&o| o != m && !is_video_name(&media[o]))
            .filter(|&o| {
                let s = fold(split_ext(&media[o]).0);
                s == vs || s == vf
            })
            .collect();
        if let [still] = stills.as_slice() {
            if let Outcome::Matched { json, .. } = out[*still] {
                out[m] = Outcome::Matched { json, trust: Trust::Loose, rule: "still's JSON" };
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn j(name: &str) -> Json {
        Json { name: name.into(), title: None }
    }

    fn jt(name: &str, title: &str) -> Json {
        Json { name: name.into(), title: Some(title.into()) }
    }

    fn run(media: &[&str], jsons: &[Json]) -> Vec<Option<(usize, Trust)>> {
        let media: Vec<String> = media.iter().map(|s| s.to_string()).collect();
        match_folder(&media, jsons)
            .into_iter()
            .map(|o| match o {
                Outcome::Matched { json, trust, .. } => Some((json, trust)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn json_names_are_read_in_every_form() {
        assert_eq!(json_target("IMG.jpg.json"), Some(("IMG.jpg".into(), None)));
        assert_eq!(json_target("IMG.HEIC.supplemental-metadata.json"), Some(("IMG.HEIC".into(), None)));
        assert_eq!(json_target("IMG.HEIC.supplemental-metadata(1).json"), Some(("IMG.HEIC".into(), Some(1))));
        assert_eq!(json_target("IMG.HEIC(1).supplemental-metadata.json"), Some(("IMG.HEIC".into(), Some(1))));
        assert_eq!(json_target("IMG.jpg(2).json"), Some(("IMG.jpg".into(), Some(2))));
        assert_eq!(json_target("photo.jpg.suppl(1).json"), Some(("photo.jpg".into(), Some(1))));
        assert_eq!(json_target("photo.jpg.supplemental-met.JSON"), Some(("photo.jpg".into(), None)));
        // A real "(10)" in the name stays; only the duplicate index after the extension is read.
        assert_eq!(json_target("Käfersteige (10).jpg.supplemental-metadata.json"), Some(("Käfersteige (10).jpg".into(), None)));
        assert_eq!(json_target("Käfersteige (10).jpg.supplemental-metadata(1).json"), Some(("Käfersteige (10).jpg".into(), Some(1))));
        assert_eq!(json_target("metadata.txt"), None);
    }

    #[test]
    fn plain_supplemental_and_duplicate_names_match() {
        let jsons = [j("IMG_1.jpg.json"), j("IMG_2.HEIC.supplemental-metadata.json"), j("IMG_2.HEIC.supplemental-metadata(1).json"), j("IMG_3.jpg(1).json")];
        let got = run(&["IMG_1.jpg", "IMG_2.HEIC", "IMG_2(1).HEIC", "IMG_3(1).jpg"], &jsons);
        assert_eq!(got, vec![Some((0, Trust::Own)), Some((1, Trust::Own)), Some((2, Trust::Own)), Some((3, Trust::Own))]);
    }

    #[test]
    fn a_real_bracket_in_the_name_is_kept_apart_from_the_duplicate_index() {
        let jsons = [j("Käfersteige (10).jpg.supplemental-metadata.json"), j("Käfersteige (10).jpg.supplemental-metadata(1).json")];
        assert_eq!(run(&["Käfersteige (10)(1).jpg", "Käfersteige (10).jpg"], &jsons), vec![Some((1, Trust::Own)), Some((0, Trust::Own))]);
    }

    #[test]
    fn the_title_finds_a_renamed_file_and_names_are_compared_folded() {
        let jsons = [jt("abc.json", "Holiday.jpg"), j("Cafe\u{301}.JPG.json")];
        // macOS gives decomposed names (NFD); the JSON was written composed or the other way round.
        assert_eq!(run(&["Holiday.jpg", "café.jpg"], &jsons), vec![Some((0, Trust::Own)), Some((1, Trust::Own))]);
    }

    #[test]
    fn names_cut_short_to_fit_match_only_when_unique() {
        let long = "PXL_20230803_102030123_this_is_a_very_long_name.jpg";
        let cut: String = long.chars().take(46).collect();
        assert_eq!(run(&[long], &[j(&format!("{cut}.json"))]), vec![Some((0, Trust::Own))]);
        // Two long names cut to the same 46 characters: neither is matched, both are listed.
        let other = "PXL_20230803_102030123_this_is_a_very_long_name_too.jpg";
        let media: Vec<String> = [long, other].iter().map(|s| s.to_string()).collect();
        assert_eq!(match_folder(&media, &[j(&format!("{cut}.json"))]), vec![Outcome::Ambiguous, Outcome::Ambiguous]);
    }

    #[test]
    fn live_photo_and_motion_videos_take_the_stills_json_loosely() {
        let jsons = [j("IMG_9.HEIC.supplemental-metadata.json"), j("PXL_1.MP.jpg.supplemental-metadata.json")];
        let got = run(&["IMG_9.HEIC", "IMG_9.MOV", "PXL_1.MP.jpg", "PXL_1.MP", "ALONE.mp4"], &jsons);
        assert_eq!(got, vec![Some((0, Trust::Own)), Some((0, Trust::Loose)), Some((1, Trust::Own)), Some((1, Trust::Loose)), None]);
    }

    #[test]
    fn edited_copies_share_the_originals_json_in_any_language_and_cut_short() {
        let jsons = [j("IMG_5.jpg.json"), j("DSC_7.jpg.supplemental-metadata.json")];
        let got = run(&["IMG_5.jpg", "IMG_5-edited.jpg", "IMG_5-bearbeitet(1).jpg", "IMG_5-edi.jpg", "DSC_7-modifié.jpg"], &jsons);
        assert_eq!(got, vec![Some((0, Trust::Own)), Some((0, Trust::Own)), Some((0, Trust::Own)), Some((0, Trust::Own)), Some((1, Trust::Own))]);
        // A dash that isn't an edit word is left alone.
        assert_eq!(run(&["IMG_5-beach.jpg"], &jsons), vec![None]);
    }

    #[test]
    fn a_json_with_two_possible_files_matches_neither() {
        // Same name in two cases: on a case-sensitive system both exist, and the folded rule can't choose.
        let got = match_folder(&["a.JPG".into(), "A.jpg".into()], &[j("a.jpg.json")]);
        assert_eq!(got, vec![Outcome::Ambiguous, Outcome::Ambiguous]);
    }
}
