//! Folder settings apply to paths relative to the music library root.
use std::collections::BTreeSet;

use diesel::prelude::*;

use crate::db::{models, schema::*, store};

pub const COLLECTIONS: &str = "music_collection_folders";
pub const HEADINGS: &str = "music_release_headings";

pub fn paths(value: &str) -> anyhow::Result<BTreeSet<String>> {
    value
        .lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            anyhow::ensure!(
                !line.contains(['\\', '\0'])
                    && line.as_bytes().get(1..3) != Some(b":/")
                    && line.split('/').all(|part| !matches!(part, "" | "." | "..")),
                "Enter a music-library-relative folder path on each line: {line:?}"
            );
            Ok(line.to_owned())
        })
        .collect()
}

pub fn configured(conn: &mut SqliteConnection, key: &str) -> anyhow::Result<BTreeSet<String>> {
    paths(&store::get_setting(conn, key)?.unwrap_or_default())
}

// The slash and its next byte bound an exact path prefix under SQLite's binary collation.
// This also treats SQL wildcard characters in real folder names as literal characters.
pub fn tracks(
    conn: &mut SqliteConnection,
    path: &str,
) -> QueryResult<Vec<(models::Track, Option<String>)>> {
    tracks::table
        .left_join(artists::table.on(tracks::artist_id.eq(artists::id.nullable())))
        .filter(tracks::library_id.eq("lib:music"))
        .filter(tracks::root_relative_path.ge(format!("{path}/")))
        .filter(tracks::root_relative_path.lt(format!("{path}0")))
        .filter(
            diesel::dsl::sql::<diesel::sql_types::Bool>("instr(substr(root_relative_path, length(")
                .bind::<diesel::sql_types::Text, _>(path)
                .sql(") + 2), '/') = 0"),
        )
        .select((models::Track::as_select(), artists::name.nullable()))
        .order((tracks::title.asc(), tracks::root_relative_path.asc()))
        .load(conn)
}

pub fn releases(conn: &mut SqliteConnection, path: &str) -> QueryResult<Vec<models::Album>> {
    let ids = tracks::table
        .filter(tracks::library_id.eq("lib:music"))
        .filter(tracks::root_relative_path.ge(format!("{path}/")))
        .filter(tracks::root_relative_path.lt(format!("{path}0")))
        .filter(tracks::album_id.is_not_null())
        .select(tracks::album_id.assume_not_null());
    albums::table
        .filter(albums::id.eq_any(ids))
        .order((albums::title.asc(), albums::id.asc()))
        .select(models::Album::as_select())
        .load(conn)
}
