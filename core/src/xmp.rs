//! XMP sidecars: written beside files a folder receives, sent to Immich when a source knows more than the file holds,
//! and read from folders so other destinations get that metadata too.

use crate::asset::{Asset, Location};
use chrono::{DateTime, NaiveDateTime, Utc};

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// XMP's GPS form: degrees, minutes with decimals, and the hemisphere (`9,54.123456N`).
fn gps(value: f64, positive: char, negative: char) -> String {
    let hemi = if value < 0.0 { negative } else { positive };
    let v = value.abs();
    let deg = v.trunc();
    format!("{},{:.6}{}", deg as i64, (v - deg) * 60.0, hemi)
}

fn parse_gps(s: &str) -> Option<f64> {
    let s = s.trim();
    let (body, hemi) = s.split_at(s.len().checked_sub(1)?);
    let sign = match hemi {
        "N" | "E" => 1.0,
        "S" | "W" => -1.0,
        _ => return s.parse().ok(),
    };
    let mut parts = body.split(',');
    let deg: f64 = parts.next()?.parse().ok()?;
    let min: f64 = parts.next().map(|m| m.parse().ok()).unwrap_or(Some(0.0))?;
    let sec: f64 = parts.next().map(|m| m.parse().ok()).unwrap_or(Some(0.0))?;
    Some(sign * (deg + min / 60.0 + sec / 3600.0))
}

/// The sidecar for what `asset` knows: capture date, location, description, and favourite as a 5-star rating.
pub fn write(asset: &Asset) -> String {
    let mut attrs = String::new();
    let mut elements = String::new();
    if let Some(t) = asset.taken {
        let d = t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        attrs.push_str(&format!("\n    exif:DateTimeOriginal=\"{d}\"\n    photoshop:DateCreated=\"{d}\""));
    }
    if let Some(Location { latitude, longitude }) = asset.location {
        attrs.push_str(&format!(
            "\n    exif:GPSLatitude=\"{}\"\n    exif:GPSLongitude=\"{}\"",
            gps(latitude, 'N', 'S'),
            gps(longitude, 'E', 'W')
        ));
    }
    if asset.favorite {
        attrs.push_str("\n    xmp:Rating=\"5\"");
    }
    if let Some(d) = &asset.description {
        elements.push_str(&format!(
            "\n   <dc:description>\n    <rdf:Alt>\n     <rdf:li xml:lang=\"x-default\">{}</rdf:li>\n    </rdf:Alt>\n   </dc:description>",
            escape(d)
        ));
    }
    format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"Gallery Syncher\">\n <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n  <rdf:Description rdf:about=\"\"\n    xmlns:exif=\"http://ns.adobe.com/exif/1.0/\"\n    xmlns:photoshop=\"http://ns.adobe.com/photoshop/1.0/\"\n    xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\"\n    xmlns:dc=\"http://purl.org/dc/elements/1.1/\"{attrs}>{elements}\n  </rdf:Description>\n </rdf:RDF>\n</x:xmpmeta>\n<?xpacket end=\"w\"?>\n"
    )
}

/// A property's value, written as an attribute (`name="v"`) or an element (`<name>v</name>`, or the first
/// `rdf:li` inside it).
fn property(xml: &str, name: &str) -> Option<String> {
    let attr = format!("{name}=\"");
    if let Some(i) = xml.find(&attr) {
        let rest = &xml[i + attr.len()..];
        return rest.find('"').map(|j| unescape(&rest[..j]));
    }
    let open = format!("<{name}");
    let i = xml.find(&open)?;
    let rest = &xml[i + open.len()..];
    let rest = &rest[rest.find('>')? + 1..];
    let end = rest.find(&format!("</{name}>"))?;
    let inner = &rest[..end];
    if let Some(li) = inner.find("<rdf:li") {
        let after = &inner[li..];
        let start = after.find('>')? + 1;
        let stop = after.find("</rdf:li>")?;
        return Some(unescape(after[start..stop].trim()));
    }
    Some(unescape(inner.trim()))
}

fn parse_date(s: &str) -> Option<DateTime<Utc>> {
    if let Ok(d) = DateTime::parse_from_rfc3339(s) {
        return Some(d.with_timezone(&Utc));
    }
    for f in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S", "%Y:%m:%d %H:%M:%S", "%Y-%m-%dT%H:%M"] {
        if let Ok(n) = NaiveDateTime::parse_from_str(s, f) {
            return Some(n.and_utc());
        }
    }
    None
}

/// What a sidecar says, put into `asset` (only the fields it names).
pub fn read_into(xml: &str, asset: &mut Asset) {
    let date = ["exif:DateTimeOriginal", "photoshop:DateCreated", "xmp:CreateDate"]
        .iter()
        .find_map(|k| property(xml, k).and_then(|v| parse_date(&v)));
    if date.is_some() {
        asset.taken = date;
    }
    if let (Some(la), Some(lo)) = (
        property(xml, "exif:GPSLatitude").and_then(|v| parse_gps(&v)),
        property(xml, "exif:GPSLongitude").and_then(|v| parse_gps(&v)),
    ) {
        asset.location = Some(Location { latitude: la, longitude: lo });
    }
    if let Some(d) = property(xml, "dc:description").filter(|d| !d.is_empty()) {
        asset.description = Some(d);
    }
    if let Some(r) = property(xml, "xmp:Rating").and_then(|r| r.parse::<i32>().ok()) {
        asset.favorite = r >= 5;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset::{Kind, Origin};
    use chrono::TimeZone;

    fn blank() -> Asset {
        Asset {
            origin: Origin::File("x.jpg".into()),
            filename: "x.jpg".into(),
            relative: "x.jpg".into(),
            kind: Kind::Photo,
            size: 1,
            modified: Utc.with_ymd_and_hms(2020, 1, 1, 0, 0, 0).unwrap(),
            taken: None,
            location: None,
            description: None,
            favorite: false,
            albums: vec![],
            sidecar: None,
            live_video: None,
            is_live_video: false,
            inside_date: None,
            duration_ms: None,
            archived: false,
        }
    }

    #[test]
    fn a_written_sidecar_reads_back_the_same() {
        let mut a = blank();
        a.taken = Some(Utc.with_ymd_and_hms(2019, 8, 3, 10, 20, 30).unwrap());
        a.location = Some(Location { latitude: 9.934_567, longitude: -84.087_654 });
        a.description = Some("Beach <day> & \"sun\"".into());
        a.favorite = true;
        let xml = write(&a);
        let mut b = blank();
        read_into(&xml, &mut b);
        assert_eq!(b.taken, a.taken);
        assert_eq!(b.description, a.description);
        assert!(b.favorite);
        let l = b.location.unwrap();
        assert!((l.latitude - 9.934_567).abs() < 1e-6 && (l.longitude + 84.087_654).abs() < 1e-6);
    }

    #[test]
    fn reads_element_forms_and_other_writers_dates() {
        let xml = "<x><exif:DateTimeOriginal>2001:02:03 04:05:06</exif:DateTimeOriginal><xmp:Rating>3</xmp:Rating></x>";
        let mut a = blank();
        a.favorite = true;
        read_into(xml, &mut a);
        assert_eq!(a.taken, Some(Utc.with_ymd_and_hms(2001, 2, 3, 4, 5, 6).unwrap()));
        assert!(!a.favorite);
        assert_eq!(parse_gps("12,30.0S"), Some(-12.5));
        assert_eq!(parse_gps("1.5"), Some(1.5));
    }
}
