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
        if title.is_empty()
            || title.starts_with("Unknown")
            || artist.is_empty()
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
}
#[derive(Deserialize)]
struct Artist {
    name: String,
}

#[derive(Debug, PartialEq)]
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
    title: String,
    length: Option<i64>,
}

fn tracklist_matches<'a>(tracks: impl Iterator<Item = (&'a str, i64)>, media: &[Medium]) -> bool {
    let mut local: Vec<_> = tracks.map(|(title, ms)| (normalized(title), ms)).collect();
    // A hidden untitled outro can share the last indexed track on a CD.
    let mut remote: Vec<_> = media
        .iter()
        .flat_map(|m| &m.tracks)
        .map(|r| {
            (
                normalized(r.title.strip_suffix(" / [untitled]").unwrap_or(&r.title)),
                r.length.unwrap_or(0),
            )
        })
        .collect();
    // Untagged track numbers and repeated song titles are common on older rips.
    local.sort_unstable();
    remote.sort_unstable();
    !local.is_empty()
        && local.len() == remote.len()
        && local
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
        let Some(cover) = match_cover(&search, title, artist, year, music.then_some(tracks.len()))
        else {
            return Ok(None);
        };
        let path = cover.path();
        if music {
            let release = match cover {
                Cover::Release(id) => id,
                Cover::Group(_) => {
                    #[derive(Deserialize)]
                    struct GroupArt {
                        release: String,
                    }
                    let Some(metadata) = self.archive(&path)? else {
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
            #[derive(Deserialize)]
            #[serde(rename_all = "kebab-case")]
            struct Detail {
                media: Vec<Medium>,
                release_group: Group,
            }
            let detail: Detail = self
                .musicbrainz(
                    &format!("{MB}/{release}"),
                    &[("fmt", "json"), ("inc", "recordings release-groups")],
                )?
                .json()?;
            if matches!(cover,Cover::Group(id) if detail.release_group.id != id)
                || !tracklist_matches(
                    tracks.iter().map(|t| (t.title.as_str(), t.duration_ms)),
                    &detail.media,
                )
            {
                return Ok(None);
            }
        }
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
    fn verifies_track_names_lengths_and_multiplicity() {
        let local = [
            ("Across the Night", 337685),
            ("After All These Years", 594808),
        ];
        let mut media = vec![Medium {
            tracks: vec![
                Recording {
                    title: "After All These Years / [untitled]".into(),
                    length: Some(594746),
                },
                Recording {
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
