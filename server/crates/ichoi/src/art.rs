//! External cover-art lookup. Store results in the database so media folders can be read-only.
//! A manual choice always takes precedence over a downloaded image.

use std::io::Read;
use std::time::{Duration, Instant};

use crate::db::models::Track;
use reqwest::blocking::{Client, Response};
use serde::Deserialize;
use uuid::Uuid;

use diesel::SqliteConnection;

use crate::artwork;
use crate::db::store;

#[derive(Debug, Default)]
pub struct ArtStats {
    pub fetched: usize,
    pub skipped: usize,
    pub failed: usize,
    pub deferred: usize,
}

/// Fetch cover art for up to `limit` albums that currently have none.
pub fn fetch_missing(conn: &mut SqliteConnection, limit: usize) -> anyhow::Result<ArtStats> {
    let client = reqwest::blocking::Client::builder()
        .user_agent(format!(
            "Ichoi/{} (https://github.com/catalystcommunity/ichoi)",
            crate::version()
        ))
        .timeout(Duration::from_secs(25))
        .build()?;

    let mut service = Lookup {
        client,
        last_request: None,
    };
    let albums = store::albums_without_cover(conn, limit as i64)?;
    log::info!("art: {} albums missing cover art", albums.len());
    let mut stats = ArtStats::default();

    for album in albums {
        if artwork::has_stored(conn, "album", &album.id)? {
            store::mark_art_checked(conn, &album.id)?;
            stats.skipped += 1;
            continue;
        }

        let artist = match &album.artist_id {
            Some(id) => store::get_artist(conn, id)?
                .map(|a| a.name)
                .unwrap_or_default(),
            None => String::new(),
        };
        let title = store::artwork_lookup_title(conn, &album)?;
        if normalized(&title).is_empty()
            || title.starts_with("Unknown")
            || normalized(&artist).is_empty()
            || artist.starts_with("Unknown")
        {
            store::mark_art_checked(conn, &album.id)?;
            stats.skipped += 1;
            continue;
        }
        let tracks = store::tracks_for_album(conn, &album.id)?;
        if tracks.is_empty() {
            store::mark_art_checked(conn, &album.id)?;
            stats.skipped += 1;
            continue;
        }

        match service.fetch(&title, &artist, album.year, &tracks) {
            Ok(Some(bytes)) => {
                let art = match artwork::normalize(&bytes, 1600) {
                    Ok(art) => art,
                    Err(error) => {
                        log::warn!("art: invalid image for {}: {error}", album.title);
                        store::mark_art_checked(conn, &album.id)?;
                        stats.failed += 1;
                        continue;
                    }
                };
                artwork::save(conn, "album", &album.id, "automatic", &art, None)?;
                store::mark_art_checked(conn, &album.id)?;
                stats.fetched += 1;
                log::info!("art: saved {} — {}", artist, album.title);
            }
            Ok(None) => {
                store::mark_art_checked(conn, &album.id)?;
                stats.failed += 1;
            }
            Err(e) => {
                // An unavailable provider must not permanently suppress this album.
                log::warn!("art: deferred {artist} — {}: {e}", album.title);
                stats.deferred += 1;
            }
        }
    }
    Ok(stats)
}

const MB: &str = "https://musicbrainz.org/ws/2/release";
const MB_GROUP: &str = "https://musicbrainz.org/ws/2/release-group";
const CAA: &str = "https://coverartarchive.org";

struct Lookup {
    client: Client,
    last_request: Option<Instant>,
}

fn normalized(value: &str) -> String {
    value
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

#[derive(Deserialize)]
struct Search {
    count: usize,
    releases: Vec<Release>,
}
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Release {
    id: Uuid,
    title: String,
    score: serde_json::Value,
    artist_credit: Vec<Credit>,
    date: Option<String>,
    status: Option<String>,
    release_group: Option<Group>,
    track_count: Option<usize>,
}
#[derive(Deserialize)]
struct Group {
    id: Uuid,
}
#[derive(Deserialize)]
struct Credit {
    artist: Artist,
    name: Option<String>,
    #[serde(default)]
    joinphrase: String,
}
#[derive(Deserialize)]
struct Artist {
    name: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Cover {
    Release(Uuid),
    Group(Uuid),
}
impl Cover {
    fn path(&self) -> String {
        match self {
            Self::Release(id) => format!("release/{id}"),
            Self::Group(id) => format!("release-group/{id}"),
        }
    }
}

fn match_cover(
    search: &Search,
    title: &str,
    artist: &str,
    year: Option<i32>,
    music_tracks: Option<usize>,
) -> Option<Cover> {
    if search.count > search.releases.len() {
        return None;
    }
    let title = normalized(title);
    let artist = normalized(artist);
    if title.is_empty() || artist.is_empty() {
        return None;
    }
    let mut matches = search.releases.iter().filter(|r| {
        let credit = r
            .artist_credit
            .iter()
            .map(|c| c.artist.name.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let score = r
            .score
            .as_u64()
            .or_else(|| r.score.as_str()?.parse().ok())
            .unwrap_or(0);
        score >= 95
            && normalized(&r.title) == title
            && normalized(&credit) == artist
            && year.is_none_or(|y| {
                r.date
                    .as_deref()
                    .and_then(|d| d.split('-').next()?.parse().ok())
                    == Some(y)
            })
            && music_tracks.is_none_or(|count| {
                r.track_count == Some(count) && r.status.as_deref() != Some("Bootleg")
            })
    });
    let first = matches.next()?;
    let Some(second) = matches.next() else {
        return Some(Cover::Release(first.id));
    };
    music_tracks?;
    let group = first.release_group.as_ref()?.id;
    std::iter::once(second)
        .chain(matches)
        .all(|r| r.release_group.as_ref().is_some_and(|g| g.id == group))
        .then_some(Cover::Group(group))
}

#[derive(Deserialize)]
struct Medium {
    tracks: Vec<Recording>,
}
#[derive(Deserialize)]
struct Recording {
    #[serde(default, rename = "artist-credit")]
    credits: Vec<Credit>,
    title: String,
    length: Option<i64>,
}

fn credited_title(title: &str, credits: &[Credit]) -> Option<String> {
    let index = credits.iter().position(|c| {
        matches!(
            c.joinphrase.trim().to_ascii_lowercase().as_str(),
            "feat." | "feat" | "ft." | "ft" | "featuring"
        )
    })?;
    if title.is_empty() || index + 1 == credits.len() {
        return None;
    }
    let mut alias = title.to_owned();
    alias.push_str(&normalized(&credits[index].joinphrase));
    for guest in &credits[index + 1..] {
        alias.push_str(&normalized(
            guest.name.as_deref().unwrap_or(&guest.artist.name),
        ));
        alias.push_str(&normalized(&guest.joinphrase));
    }
    Some(alias)
}

fn tracklist_matches<'a>(tracks: impl Iterator<Item = (&'a str, i64)>, media: &[Medium]) -> bool {
    let mut local: Vec<_> = tracks.map(|(title, ms)| (normalized(title), ms)).collect();
    let mut remote = Vec::new();
    let mut guests = Vec::new();
    for track in media.iter().flat_map(|m| &m.tracks) {
        // A hidden untitled outro can share the last indexed track on a CD.
        let title = normalized(
            track
                .title
                .strip_suffix(" / [untitled]")
                .unwrap_or(&track.title),
        );
        let ms = track.length.unwrap_or(0);
        match credited_title(&title, &track.credits) {
            Some(alias) => guests.push((title, ms, alias)),
            None => remote.push((title, ms)),
        }
    }
    if local.is_empty() || local.len() != remote.len() + guests.len() {
        return false;
    }
    // A rip can put the credited guest in the title. Consume each recording once.
    local.retain(|(title, ms)| {
        if let Some(index) = guests.iter().position(|(_, duration, alias)| {
            title == alias && *ms > 0 && *duration > 0 && ms.abs_diff(*duration) <= 5000
        }) {
            guests.swap_remove(index);
            false
        } else {
            true
        }
    });
    remote.extend(guests.into_iter().map(|(title, ms, _)| (title, ms)));
    // Untagged track numbers and repeated song titles are common on older rips.
    local.sort_unstable();
    remote.sort_unstable();
    local
        .iter()
        .zip(remote)
        .all(|((title, ms), (other, duration))| {
            !title.is_empty()
                && *title == other
                && *ms > 0
                && duration > 0
                && ms.abs_diff(duration) <= 5000
        })
}

fn same_artist(credits: &[Credit], artist: &str) -> bool {
    let names = credits
        .iter()
        .map(|c| c.artist.name.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    normalized(&names.replace('&', " and ")) == normalized(&artist.replace('&', " and "))
}

// A partial rip must account for at least 70% of its own tracks and half the source.
// Apply this bound to competing editions before choosing a group.
fn enough_overlap(matches: usize, local: usize, remote: usize) -> bool {
    matches >= 3 && matches * 10 >= local * 7 && matches * 2 >= remote
}

fn unique_group(mut ids: impl Iterator<Item = Option<Uuid>>) -> Option<Uuid> {
    let first = ids.next()??;
    ids.all(|id| id == Some(first)).then_some(first)
}

fn plausible_group(search: &Search, title: &str, artist: &str, tracks: usize) -> Option<Uuid> {
    let title = normalized(title);
    unique_group(
        search
            .releases
            .iter()
            .filter(|r| {
                normalized(&r.title) == title
                    && same_artist(&r.artist_credit, artist)
                    && r.status.as_deref() != Some("Bootleg")
                    && r.track_count
                        .is_none_or(|n| enough_overlap(n.min(tracks), tracks, n))
            })
            .map(|r| r.release_group.as_ref().map(|g| g.id)),
    )
}

fn partial_tracklist_matches<'a>(
    tracks: impl Iterator<Item = (&'a str, i64)>,
    media: &[Medium],
) -> bool {
    // Guest credits can distinguish two recordings with the same song title.
    let mut remote: Vec<_> = media
        .iter()
        .flat_map(|m| &m.tracks)
        .map(|r| {
            let title = normalized(r.title.strip_suffix(" / [untitled]").unwrap_or(&r.title));
            let guest = credited_title(&title, &r.credits);
            (title, guest, r.length.unwrap_or(0))
        })
        .collect();
    let local: Vec<_> = tracks.map(|(title, ms)| (normalized(title), ms)).collect();
    let total = remote.len();
    if !enough_overlap(local.len().min(total), local.len(), total) {
        return false;
    }
    let mut distinct = std::collections::HashSet::new();
    let mut matches = 0;
    for (title, ms) in &local {
        if title.is_empty() || *ms <= 0 {
            continue;
        }
        let best = remote
            .iter()
            .enumerate()
            .filter(|(_, (base, guest, duration))| {
                (base == title || guest.as_ref() == Some(title))
                    && *duration > 0
                    && ms.abs_diff(*duration) <= 5000
            })
            .min_by_key(|(_, (_, _, duration))| ms.abs_diff(*duration));
        if let Some((index, _)) = best {
            let base = remote.swap_remove(index).0;
            // Numbered placeholders cannot identify an album even when their lengths agree.
            let label = base.trim_end_matches(|c: char| c.is_ascii_digit());
            if !matches!(label, "" | "track" | "audiotrack" | "unknown" | "untitled") {
                distinct.insert(base);
                matches += 1;
            }
        }
    }
    distinct.len() >= 3 && enough_overlap(matches, local.len(), total)
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct ReleaseDetail {
    media: Vec<Medium>,
    release_group: Group,
    status: Option<String>,
}

impl Lookup {
    fn musicbrainz(&mut self, url: &str, params: &[(&str, &str)]) -> anyhow::Result<Response> {
        if let Some(last) = self.last_request {
            std::thread::sleep(Duration::from_millis(1100).saturating_sub(last.elapsed()));
        }
        self.last_request = Some(Instant::now());
        let mut response = self.client.get(url).query(params).send()?;
        if matches!(response.status().as_u16(), 429 | 503) {
            let seconds = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
                .unwrap_or(5);
            if seconds <= 60 {
                std::thread::sleep(Duration::from_secs(seconds.max(2)));
                self.last_request = Some(Instant::now());
                response = self.client.get(url).query(params).send()?;
            }
        }
        Ok(response.error_for_status()?)
    }

    fn archive(&self, path: &str) -> anyhow::Result<Option<Response>> {
        let response = self.client.get(format!("{CAA}/{path}")).send()?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        Ok(Some(response.error_for_status()?))
    }

    fn fetch(
        &mut self,
        title: &str,
        artist: &str,
        year: Option<i32>,
        tracks: &[Track],
    ) -> anyhow::Result<Option<Vec<u8>>> {
        fn quoted(s: &str) -> String {
            s.replace('\\', "\\\\").replace('"', "\\\"")
        }
        let query = format!(
            "release:\"{}\" AND artist:\"{}\"",
            quoted(title),
            quoted(artist)
        );
        let search: Search = self
            .musicbrainz(
                &format!("{MB}/"),
                &[("query", &query), ("fmt", "json"), ("limit", "100")],
            )?
            .json()?;
        let music = tracks.iter().all(|t| t.library_id == "lib:music");
        let exact = match_cover(&search, title, artist, year, music.then_some(tracks.len()));
        if !music {
            return match exact {
                Some(cover) => self.front(cover),
                None => Ok(None),
            };
        }
        let local = || tracks.iter().map(|t| (t.title.as_str(), t.duration_ms));
        let mut checked_group = None;
        if let Some(cover) = exact {
            let detail = self.cover_release(cover)?;
            if detail
                .as_ref()
                .is_some_and(|d| tracklist_matches(local(), &d.media))
            {
                let bytes = self.front(cover)?;
                if bytes.is_some() || matches!(cover, Cover::Group(_)) {
                    return Ok(bytes);
                }
            }
            if let Cover::Group(id) = cover {
                checked_group = Some((id, detail));
            }
        }
        if tracks.len() < 3 {
            return Ok(None);
        }
        let id = if search.count <= search.releases.len() {
            plausible_group(&search, title, artist, tracks.len())
        } else {
            // A popular album can have more pressings than fit on a release search page.
            // Check group identities directly so an unseen pressing cannot hide ambiguity.
            #[derive(Deserialize)]
            struct Hit {
                id: Uuid,
                title: String,
                #[serde(rename = "artist-credit")]
                credits: Vec<Credit>,
            }
            #[derive(Deserialize)]
            struct Groups {
                count: usize,
                #[serde(rename = "release-groups")]
                groups: Vec<Hit>,
            }
            let query = format!(
                "releasegroup:\"{}\" AND artist:\"{}\"",
                quoted(title),
                quoted(artist)
            );
            let hits: Groups = self
                .musicbrainz(
                    MB_GROUP,
                    &[("query", &query), ("fmt", "json"), ("limit", "100")],
                )?
                .json()?;
            if hits.count > hits.groups.len() {
                return Ok(None);
            }
            let title = normalized(title);
            unique_group(
                hits.groups
                    .iter()
                    .filter(|g| normalized(&g.title) == title && same_artist(&g.credits, artist))
                    .map(|g| Some(g.id)),
            )
        };
        let Some(id) = id else {
            return Ok(None);
        };
        let cover = Cover::Group(id);
        let detail = match checked_group {
            Some((checked, detail)) if checked == id => detail,
            _ => self.cover_release(cover)?,
        };
        if detail.is_some_and(|d| {
            d.status.as_deref() == Some("Official") && partial_tracklist_matches(local(), &d.media)
        }) {
            self.front(cover)
        } else {
            Ok(None)
        }
    }

    fn cover_release(&mut self, cover: Cover) -> anyhow::Result<Option<ReleaseDetail>> {
        let release = match cover {
            Cover::Release(id) => id,
            Cover::Group(_) => {
                #[derive(Deserialize)]
                struct GroupArt {
                    release: String,
                }
                let Some(metadata) = self.archive(&cover.path())? else {
                    return Ok(None);
                };
                let art: GroupArt = metadata.json()?;
                art.release
                    .rsplit('/')
                    .next()
                    .unwrap_or("")
                    .parse::<Uuid>()?
            }
        };
        let detail: ReleaseDetail = self
            .musicbrainz(
                &format!("{MB}/{release}"),
                &[
                    ("fmt", "json"),
                    ("inc", "recordings release-groups artist-credits"),
                ],
            )?
            .json()?;
        if matches!(cover, Cover::Group(id) if detail.release_group.id != id) {
            return Ok(None);
        }
        Ok(Some(detail))
    }

    fn front(&self, cover: Cover) -> anyhow::Result<Option<Vec<u8>>> {
        let path = cover.path();
        let art = match self.archive(&format!("{path}/front-1200"))? {
            Some(image) => image,
            None => {
                let Some(original) = self.archive(&format!("{path}/front"))? else {
                    return Ok(None);
                };
                original
            }
        };
        let mut bytes = Vec::new();
        art.take(artwork::MAX_UPLOAD as u64 + 1)
            .read_to_end(&mut bytes)?;
        Ok(Some(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const FIRST: Uuid = Uuid::from_u128(1);
    const SECOND: Uuid = Uuid::from_u128(2);
    const GROUP: Uuid = Uuid::from_u128(3);

    fn releases() -> Search {
        let release = |id| {
            json!({"id":id, "score":"100", "status":"Official", "title":"Diorama",
            "date":"2002-03-31", "track-count":11, "artist-credit":[{"artist":{"name":"Silverchair"}}],
            "release-group":{"id":GROUP}})
        };
        serde_json::from_value(json!({"count":2,"releases":[release(FIRST),release(SECOND)]}))
            .unwrap()
    }
    #[test]
    fn editions_must_agree_on_album_identity() {
        let mut s = releases();
        let lookup = |s: &Search| match_cover(s, "Diorama", "Silverchair", Some(2002), Some(11));
        assert_eq!(lookup(&s), Some(Cover::Group(GROUP)));
        assert_eq!(
            match_cover(&s, "Diorama", "Silverchair", Some(2002), None),
            None
        );
        assert_eq!(
            match_cover(&s, "Diorama", "Different artist", Some(2002), Some(11)),
            None
        );
        assert_eq!(
            match_cover(&s, "Diorama", "Silverchair", Some(2012), Some(11)),
            None
        );
        assert_eq!(
            match_cover(&s, "Diorama", "Silverchair", Some(2002), Some(10)),
            None
        );
        s.releases[1].release_group = Some(Group { id: FIRST });
        assert_eq!(lookup(&s), None);
        s.releases.pop();
        assert_eq!(lookup(&s), None); // Another page exists.
        s.count = 1;
        assert_eq!(lookup(&s), Some(Cover::Release(FIRST)));
        s.releases[0].status = Some("Bootleg".into());
        assert_eq!(lookup(&s), None);
    }
    #[test]
    fn standard_cover_accepts_partial_rips_and_imperfect_tags() {
        let tracks: Vec<_> = (1..=10)
            .map(|i| json!({"title": format!("Album song {i}"), "length": i * 10000}))
            .collect();
        let media: Vec<Medium> = serde_json::from_value(json!([{"tracks":tracks}])).unwrap();
        let local: Vec<_> = (1..=10)
            .map(|i| (format!("Album song {i}"), i * 10000 + 200))
            .collect();
        let check = |tracks: &[(String, i64)]| {
            partial_tracklist_matches(tracks.iter().map(|(s, ms)| (s.as_str(), *ms)), &media)
        };
        assert!(check(&local[..5]));
        assert!(!check(&local[..4]));
        let mut typos = local.clone();
        for track in &mut typos[..3] {
            track.0.push('x');
        }
        assert!(check(&typos));
        typos[3].1 += 5500;
        assert!(!check(&typos));
        assert!(!check(&vec![local[0].clone(); 10]));
        assert!(!check(
            &local
                .iter()
                .map(|(s, ms)| (s.clone(), ms + 6000))
                .collect::<Vec<_>>()
        ));
    }

    #[test]
    fn numbered_placeholders_do_not_identify_an_album() {
        let media: Vec<Medium> = serde_json::from_value(json!([{"tracks":[
            {"title":"Track 01","length":10000},{"title":"Track 02","length":20000},
            {"title":"Track 03","length":30000}]}]))
        .unwrap();
        let tracks = [
            ("Track 01", 10000),
            ("Track 02", 20000),
            ("Track 03", 30000),
        ];
        assert!(!partial_tracklist_matches(tracks.into_iter(), &media));
        assert!(tracklist_matches(tracks.into_iter(), &media));
    }

    #[test]
    fn competing_plausible_groups_veto_the_standard_cover() {
        let mut s = releases();
        s.releases[0].date = Some("1884".into());
        let lookup = |s: &Search| plausible_group(s, "Diorama", "Silverchair", 10);
        assert_eq!(lookup(&s), Some(GROUP));
        s.releases[1].release_group = Some(Group { id: SECOND });
        assert_eq!(lookup(&s), None);
        s.releases[1].track_count = Some(2);
        assert_eq!(lookup(&s), Some(GROUP));
        assert_eq!(plausible_group(&s, "Wrong", "Silverchair", 10), None);
        assert_eq!(plausible_group(&s, "Diorama", "Other", 10), None);
    }

    #[test]
    fn guest_credit_must_match_the_specific_recording() {
        let media: Vec<Medium> = serde_json::from_value(json!([{"tracks":[
            {"title":"Fly", "length":292333, "artist-credit":[
                {"artist":{"name":"Sugar Ray"},"joinphrase":" feat. "},
                {"artist":{"name":"Super Cat"},"name":"Super Cat"}]},
            {"title":"Fly", "length":244600}
        ]}]))
        .unwrap();
        let check = |first, second| tracklist_matches([first, second].into_iter(), &media);
        assert!(check(("Fly (feat. Supercat)", 292310), ("Fly", 245055)));
        assert!(!check(
            ("Fly (feat. Wrong Artist)", 292310),
            ("Fly", 245055)
        ));
        assert!(!check(("Fly (feat. Supercat)", 245055), ("Fly", 292310)));
        assert!(!check(
            ("Fly (feat. Supercat)", 292310),
            ("Fly (feat. Supercat)", 292310)
        ));
        assert!(!tracklist_matches(std::iter::empty(), &[]));
    }

    #[test]
    fn verifies_track_names_lengths_and_multiplicity() {
        let local = [
            ("Across the Night", 337685),
            ("After All These Years", 594808),
        ];
        let mut media = vec![Medium {
            tracks: vec![
                Recording {
                    credits: vec![],
                    title: "After All These Years / [untitled]".into(),
                    length: Some(594746),
                },
                Recording {
                    credits: vec![],
                    title: "Across the Night".into(),
                    length: Some(337626),
                },
            ],
        }];
        assert!(tracklist_matches(local.into_iter(), &media));
        assert!(!tracklist_matches([local[0], local[0]].into_iter(), &media));
        media[0].tracks[0].length = Some(210000);
        assert!(!tracklist_matches(local.into_iter(), &media));
    }
}
