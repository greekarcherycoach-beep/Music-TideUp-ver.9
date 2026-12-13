//! Online identification (MusicBrainz text search): fills album / year / track number where they are missing.
//! (No audio fingerprinting: the match is by artist + title, accepted only when both are very similar.)
use crate::covers::{enc, get_json, similarity};
use crate::edit::{Change, Field};
use crate::model::Track;
use anyhow::Result;
use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
    pub album: String,
    pub year: Option<u32>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
}

fn sv(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

fn credit(r: &Value) -> String {
    r["artist-credit"].as_array().map(|a| a.iter().map(|c| format!("{}{}", c["name"].as_str().unwrap_or(""), c["joinphrase"].as_str().unwrap_or(""))).collect::<String>()).unwrap_or_default()
}

fn year_of(d: &str) -> Option<u32> {
    d.get(0..4).and_then(|y| y.parse().ok())
}

/// Chooses the best recording and release from a MusicBrainz recording-search response.
pub fn pick(j: &Value, artist: &str, title: &str, album_hint: &str) -> Option<Found> {
    let mut best: Option<(f32, &Value)> = None;
    for r in j["recordings"].as_array()? {
        let score = r["score"].as_i64().unwrap_or(0) as f32 / 100.0;
        let sim = 0.6 * similarity(title, &sv(r, "title")) + 0.4 * similarity(artist, &credit(r));
        let total = sim * 0.8 + score * 0.2;
        if sim >= 0.85 && best.map(|b| total > b.0).unwrap_or(true) {
            best = Some((total, r));
        }
    }
    let rec = best?.1;
    let mut rels: Vec<&Value> = rec["releases"].as_array()?.iter().filter(|r| !sv(r, "title").is_empty()).collect();
    if rels.is_empty() {
        return None;
    }
    // preference: matches the existing album tag > official album > has a date > earliest
    rels.sort_by(|a, b| {
        let key = |r: &Value| {
            let hint = if album_hint.is_empty() { 0 } else { (similarity(album_hint, &sv(r, "title")) > 0.85) as i32 };
            let official = (sv(r, "status") == "Official") as i32;
            let album = (r["release-group"]["primary-type"].as_str() == Some("Album")) as i32;
            let dated = year_of(&sv(r, "date")).is_some() as i32;
            (-hint, -official, -album, -dated, year_of(&sv(r, "date")).unwrap_or(9999))
        };
        key(a).cmp(&key(b))
    });
    let rel = rels[0];
    let mut f = Found { album: sv(rel, "title"), year: year_of(&sv(rel, "date")), ..Default::default() };
    if let Some(m) = rel["media"].as_array().and_then(|m| m.first()) {
        f.disc = m["position"].as_u64().map(|v| v as u32);
        if let Some(tr) = m["track"].as_array().and_then(|t| t.first()) {
            f.track = tr["number"].as_str().and_then(|n| n.trim().parse().ok());
        }
    }
    Some(f)
}

pub fn lookup(t: &Track) -> Result<Option<Found>> {
    let q = |s: &str| s.replace('"', " ");
    let query = format!("recording:\"{}\" AND artist:\"{}\"", q(&t.title), q(&t.artist));
    let j = get_json(&format!("https://musicbrainz.org/ws/2/recording/?query={}&fmt=json&limit=6", enc(&query)), &[])?;
    Ok(pick(&j, &t.artist, &t.title, &t.album))
}

/// Only missing fields are proposed (existing tags are never overwritten).
pub fn to_change(t: &Track, f: &Found) -> Change {
    let mut ch = Change::default();
    let mut add = |field: Field, new: String| {
        if !new.is_empty() && field.get(t).is_empty() {
            ch.fields.push((field, String::new(), new));
        }
    };
    add(Field::Album, f.album.clone());
    if let Some(y) = f.year {
        add(Field::Year, y.to_string());
    }
    if let Some(n) = f.track {
        add(Field::Track, n.to_string());
    }
    if let Some(d) = f.disc {
        if d > 1 {
            add(Field::Disc, d.to_string());
        }
    }
    ch
}

pub fn needs_lookup(t: &Track) -> bool {
    !t.artist.trim().is_empty() && !t.title.trim().is_empty() && (t.album.trim().is_empty() || t.year.is_none() || t.track.is_none())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn picks_official_album_release() {
        let j = json!({"recordings":[
          {"score":100,"title":"One More Time","artist-credit":[{"name":"Daft Punk"}],"releases":[
            {"title":"One More Time (single)","status":"Official","date":"2000-11-13","release-group":{"primary-type":"Single"},"media":[{"position":1,"track":[{"number":"1"}]}]},
            {"title":"Discovery","status":"Official","date":"2001-03-12","release-group":{"primary-type":"Album"},"media":[{"position":1,"track":[{"number":"2"}]}]},
            {"title":"Bootleg","status":"Bootleg","date":"1999","release-group":{"primary-type":"Album"},"media":[]}
          ]},
          {"score":60,"title":"Something Else","artist-credit":[{"name":"Other"}],"releases":[]}
        ]});
        let f = pick(&j, "Daft Punk", "One More Time", "").unwrap();
        assert_eq!(f, Found { album: "Discovery".into(), year: Some(2001), track: Some(2), disc: Some(1) });
        // an existing album tag steers the choice
        let g = pick(&j, "Daft Punk", "One More Time", "One More Time (single)").unwrap();
        assert_eq!(g.album, "One More Time (single)");
        // poor match is rejected
        assert!(pick(&j, "Someone", "Unrelated song", "").is_none());
    }

    #[test]
    fn only_fills_gaps() {
        let t = Track { artist: "A".into(), title: "B".into(), album: "Mine".into(), ..Default::default() };
        let f = Found { album: "Other".into(), year: Some(2001), track: Some(3), disc: Some(1) };
        let c = to_change(&t, &f);
        assert_eq!(c.fields.len(), 2); // year + track, album untouched
        assert!(needs_lookup(&t));
    }
}
