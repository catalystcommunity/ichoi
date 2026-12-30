//! Query functions over the pool's connection. Handlers call these; nothing here owns a
//! connection or a transaction.

use diesel::prelude::*;

use super::models::*;
use super::schema::*;

// ---------------------------------------------------------------------------- accounts

pub fn count_accounts(conn: &mut SqliteConnection) -> QueryResult<i64> {
    accounts::table.count().get_result(conn)
}

pub fn get_account(conn: &mut SqliteConnection, id: &str) -> QueryResult<Option<Account>> {
    accounts::table
        .find(id)
        .select(Account::as_select())
        .first(conn)
        .optional()
}

pub fn upsert_account(conn: &mut SqliteConnection, row: &Account) -> QueryResult<()> {
    diesel::insert_into(accounts::table)
        .values(row)
        .on_conflict(accounts::id)
        .do_update()
        .set(row)
        .execute(conn)?;
    Ok(())
}

/// Refresh LinkKeys-owned profile fields without changing local authorization.
pub fn upsert_linkkeys_account(
    conn: &mut SqliteConnection,
    id: &str,
    handle: &str,
    display_name: Option<&str>,
) -> QueryResult<Account> {
    let now = chrono::Utc::now().to_rfc3339();
    diesel::insert_into(accounts::table)
        .values((
            accounts::id.eq(id),
            accounts::handle.eq(handle),
            accounts::display_name.eq(display_name),
            accounts::role.eq("member"),
            accounts::created_at.eq(&now),
        ))
        .on_conflict(accounts::id)
        .do_update()
        .set((
            accounts::handle.eq(handle),
            accounts::display_name.eq(display_name),
        ))
        .execute(conn)?;
    accounts::table
        .find(id)
        .select(Account::as_select())
        .first(conn)
}

pub fn set_role(conn: &mut SqliteConnection, id: &str, role: &str) -> QueryResult<()> {
    diesel::update(accounts::table.find(id))
        .set(accounts::role.eq(role))
        .execute(conn)?;
    Ok(())
}

pub fn list_accounts(
    conn: &mut SqliteConnection,
    offset: i64,
    limit: i64,
) -> QueryResult<Vec<Account>> {
    accounts::table
        .order(accounts::handle.asc())
        .offset(offset)
        .limit(limit)
        .select(Account::as_select())
        .load(conn)
}

pub fn count_admin_accounts(conn: &mut SqliteConnection) -> QueryResult<i64> {
    accounts::table
        .filter(accounts::role.eq("admin"))
        .count()
        .get_result(conn)
}

pub fn delete_account_row(conn: &mut SqliteConnection, id: &str) -> QueryResult<usize> {
    diesel::delete(accounts::table.find(id)).execute(conn)
}

// ---------------------------------------------------------------------- account blocks

pub fn block_account(conn: &mut SqliteConnection, row: &AccountBlock) -> QueryResult<()> {
    diesel::insert_into(account_blocks::table)
        .values(row)
        .on_conflict((
            account_blocks::blocker_account_id,
            account_blocks::blocked_account_id,
        ))
        .do_nothing()
        .execute(conn)?;
    Ok(())
}

pub fn unblock_account(
    conn: &mut SqliteConnection,
    blocker_account_id: &str,
    blocked_account_id: &str,
) -> QueryResult<()> {
    diesel::delete(
        account_blocks::table
            .filter(account_blocks::blocker_account_id.eq(blocker_account_id))
            .filter(account_blocks::blocked_account_id.eq(blocked_account_id)),
    )
    .execute(conn)?;
    Ok(())
}

/// One page of blocks with each blocked account row, in one query.
pub fn list_account_blocks(
    conn: &mut SqliteConnection,
    blocker_account_id: &str,
    offset: i64,
    limit: i64,
) -> QueryResult<Vec<(AccountBlock, Account)>> {
    account_blocks::table
        .inner_join(accounts::table.on(accounts::id.eq(account_blocks::blocked_account_id)))
        .filter(account_blocks::blocker_account_id.eq(blocker_account_id))
        .order((
            account_blocks::created_at.asc(),
            account_blocks::blocked_account_id.asc(),
        ))
        .offset(offset)
        .limit(limit)
        .select((AccountBlock::as_select(), Account::as_select()))
        .load(conn)
}

pub fn count_account_blocks(
    conn: &mut SqliteConnection,
    blocker_account_id: &str,
) -> QueryResult<i64> {
    account_blocks::table
        .filter(account_blocks::blocker_account_id.eq(blocker_account_id))
        .count()
        .get_result(conn)
}

pub fn blocked_account_ids(
    conn: &mut SqliteConnection,
    blocker_account_id: &str,
) -> QueryResult<Vec<String>> {
    account_blocks::table
        .filter(account_blocks::blocker_account_id.eq(blocker_account_id))
        .select(account_blocks::blocked_account_id)
        .load(conn)
}

pub fn account_is_blocked(
    conn: &mut SqliteConnection,
    blocker_account_id: &str,
    blocked_account_id: &str,
) -> QueryResult<bool> {
    diesel::select(diesel::dsl::exists(
        account_blocks::table
            .filter(account_blocks::blocker_account_id.eq(blocker_account_id))
            .filter(account_blocks::blocked_account_id.eq(blocked_account_id)),
    ))
    .get_result(conn)
}

// ---------------------------------------------------------------------------- sessions

pub fn create_session(
    conn: &mut SqliteConnection,
    token_sha256: &str,
    account_id: &str,
    expires_at: &str,
) -> QueryResult<()> {
    let row = Session {
        token_sha256: token_sha256.to_string(),
        account_id: account_id.to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
        expires_at: expires_at.to_string(),
    };
    diesel::insert_into(sessions::table)
        .values(&row)
        .execute(conn)?;
    Ok(())
}

pub fn account_for_token(
    conn: &mut SqliteConnection,
    token_sha256: &str,
) -> QueryResult<Option<Account>> {
    sessions::table
        .inner_join(accounts::table.on(accounts::id.eq(sessions::account_id)))
        .filter(sessions::token_sha256.eq(token_sha256))
        .filter(sessions::expires_at.gt(chrono::Utc::now().to_rfc3339()))
        .select(Account::as_select())
        .first(conn)
        .optional()
}

pub fn delete_session(conn: &mut SqliteConnection, token_sha256: &str) -> QueryResult<()> {
    diesel::delete(sessions::table.find(token_sha256)).execute(conn)?;
    Ok(())
}

// ---------------------------------------------------------------------------- settings

pub fn get_setting(conn: &mut SqliteConnection, key: &str) -> QueryResult<Option<String>> {
    settings::table
        .find(key)
        .select(settings::value)
        .first(conn)
        .optional()
}

pub fn set_setting(conn: &mut SqliteConnection, key: &str, value: &str) -> QueryResult<()> {
    let row = Setting {
        key: key.to_string(),
        value: value.to_string(),
    };
    diesel::insert_into(settings::table)
        .values(&row)
        .on_conflict(settings::key)
        .do_update()
        .set(&row)
        .execute(conn)?;
    Ok(())
}

pub fn all_settings(conn: &mut SqliteConnection) -> QueryResult<Vec<Setting>> {
    settings::table.select(Setting::as_select()).load(conn)
}

// ----------------------------------------------------------- LinkKeys local RP

pub fn active_local_rp_identity(
    conn: &mut SqliteConnection,
) -> QueryResult<Option<LinkkeysLocalRpIdentity>> {
    linkkeys_local_rp_identities::table
        .filter(linkkeys_local_rp_identities::active.eq(1))
        .select(LinkkeysLocalRpIdentity::as_select())
        .first(conn)
        .optional()
}

pub fn insert_local_rp_identity(
    conn: &mut SqliteConnection,
    row: &LinkkeysLocalRpIdentity,
) -> QueryResult<()> {
    diesel::insert_into(linkkeys_local_rp_identities::table)
        .values(row)
        .execute(conn)?;
    Ok(())
}

/// Make `row` the active identity. The previous identity stays stored, inactive.
pub fn replace_local_rp_identity(
    conn: &mut SqliteConnection,
    row: &LinkkeysLocalRpIdentity,
) -> QueryResult<()> {
    crate::db::write_transaction(conn, |conn| {
        diesel::update(linkkeys_local_rp_identities::table)
            .set(linkkeys_local_rp_identities::active.eq(0))
            .execute(conn)?;
        insert_local_rp_identity(conn, row)
    })
}

pub fn find_linkkeys_attempt(
    conn: &mut SqliteConnection,
    attempt_sha256: &str,
) -> QueryResult<Option<LinkkeysLoginAttempt>> {
    linkkeys_login_attempts::table
        .find(attempt_sha256)
        .select(LinkkeysLoginAttempt::as_select())
        .first(conn)
        .optional()
}

pub fn add_linkkeys_trust(
    conn: &mut SqliteConnection,
    domain: &str,
    handle: Option<&str>,
    source: &str,
) -> QueryResult<()> {
    let row = LinkkeysTrustedIdentity {
        domain: domain.to_string(),
        handle: handle.unwrap_or_default().to_string(),
        source: source.to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
    };
    diesel::insert_into(linkkeys_trusted_identities::table)
        .values(&row)
        .on_conflict((
            linkkeys_trusted_identities::domain,
            linkkeys_trusted_identities::handle,
        ))
        .do_nothing()
        .execute(conn)?;
    Ok(())
}

pub fn replace_configured_linkkeys_trust(
    conn: &mut SqliteConnection,
    identities: &[(String, Option<String>)],
) -> QueryResult<()> {
    crate::db::write_transaction(conn, |conn| {
        diesel::delete(
            linkkeys_trusted_identities::table
                .filter(linkkeys_trusted_identities::source.eq("config")),
        )
        .execute(conn)?;
        for (domain, handle) in identities {
            add_linkkeys_trust(conn, domain, handle.as_deref(), "config")?;
        }
        Ok(())
    })
}

pub fn list_linkkeys_trust(
    conn: &mut SqliteConnection,
) -> QueryResult<Vec<LinkkeysTrustedIdentity>> {
    linkkeys_trusted_identities::table
        .order((
            linkkeys_trusted_identities::domain.asc(),
            linkkeys_trusted_identities::handle.asc(),
        ))
        .select(LinkkeysTrustedIdentity::as_select())
        .load(conn)
}

pub fn remove_linkkeys_trust(
    conn: &mut SqliteConnection,
    domain: &str,
    handle: Option<&str>,
) -> QueryResult<usize> {
    diesel::delete(
        linkkeys_trusted_identities::table
            .filter(linkkeys_trusted_identities::domain.eq(domain))
            .filter(linkkeys_trusted_identities::handle.eq(handle.unwrap_or_default()))
            .filter(linkkeys_trusted_identities::source.ne("config")),
    )
    .execute(conn)
}

pub fn linkkeys_identity_is_trusted(
    conn: &mut SqliteConnection,
    domain: &str,
    handle: Option<&str>,
) -> QueryResult<bool> {
    let handle = handle.unwrap_or_default();
    let count: i64 = linkkeys_trusted_identities::table
        .filter(linkkeys_trusted_identities::domain.eq(domain))
        .filter(
            linkkeys_trusted_identities::handle
                .eq("")
                .or(linkkeys_trusted_identities::handle.eq(handle)),
        )
        .count()
        .get_result(conn)?;
    Ok(count > 0)
}

pub fn create_linkkeys_attempt(
    conn: &mut SqliteConnection,
    row: &LinkkeysLoginAttempt,
) -> QueryResult<()> {
    diesel::insert_into(linkkeys_login_attempts::table)
        .values(row)
        .execute(conn)?;
    Ok(())
}

pub fn purge_expired_linkkeys_state(conn: &mut SqliteConnection, now: &str) -> QueryResult<()> {
    diesel::delete(
        linkkeys_login_attempts::table.filter(linkkeys_login_attempts::expires_at.le(now)),
    )
    .execute(conn)?;
    diesel::delete(
        linkkeys_login_exchanges::table.filter(linkkeys_login_exchanges::expires_at.le(now)),
    )
    .execute(conn)?;
    Ok(())
}

pub fn consume_linkkeys_attempt(
    conn: &mut SqliteConnection,
    attempt_sha256: &str,
) -> QueryResult<Option<LinkkeysLoginAttempt>> {
    crate::db::write_transaction(conn, |conn| {
        let row = linkkeys_login_attempts::table
            .find(attempt_sha256)
            .select(LinkkeysLoginAttempt::as_select())
            .first(conn)
            .optional()?;
        diesel::delete(linkkeys_login_attempts::table.find(attempt_sha256)).execute(conn)?;
        Ok(row)
    })
}

pub fn create_linkkeys_exchange(
    conn: &mut SqliteConnection,
    row: &LinkkeysLoginExchange,
) -> QueryResult<()> {
    diesel::insert_into(linkkeys_login_exchanges::table)
        .values(row)
        .execute(conn)?;
    Ok(())
}

pub fn consume_linkkeys_exchange(
    conn: &mut SqliteConnection,
    code_sha256: &str,
) -> QueryResult<Option<LinkkeysLoginExchange>> {
    crate::db::write_transaction(conn, |conn| {
        let row = linkkeys_login_exchanges::table
            .find(code_sha256)
            .select(LinkkeysLoginExchange::as_select())
            .first(conn)
            .optional()?;
        diesel::delete(linkkeys_login_exchanges::table.find(code_sha256)).execute(conn)?;
        Ok(row)
    })
}

// ------------------------------------------------------------------- trusted domains

pub fn add_trusted_domain(conn: &mut SqliteConnection, domain: &str) -> QueryResult<()> {
    diesel::insert_or_ignore_into(trusted_domains::table)
        .values(trusted_domains::domain.eq(domain))
        .execute(conn)?;
    Ok(())
}

pub fn list_trusted_domains(conn: &mut SqliteConnection) -> QueryResult<Vec<String>> {
    trusted_domains::table
        .order(trusted_domains::domain.asc())
        .select(trusted_domains::domain)
        .load(conn)
}

// --------------------------------------------------------------------------- libraries

pub fn upsert_library(conn: &mut SqliteConnection, row: &Library) -> QueryResult<()> {
    diesel::insert_into(libraries::table)
        .values(row)
        .on_conflict(libraries::id)
        .do_update()
        .set(row)
        .execute(conn)?;
    Ok(())
}

pub fn list_libraries(conn: &mut SqliteConnection) -> QueryResult<Vec<Library>> {
    libraries::table.select(Library::as_select()).load(conn)
}

pub fn get_library(conn: &mut SqliteConnection, id: &str) -> QueryResult<Option<Library>> {
    libraries::table
        .find(id)
        .select(Library::as_select())
        .first(conn)
        .optional()
}

// ----------------------------------------------------------------- artists / albums

pub fn upsert_artist(conn: &mut SqliteConnection, row: &Artist) -> QueryResult<()> {
    diesel::insert_into(artists::table)
        .values(row)
        .on_conflict(artists::id)
        .do_update()
        .set(row)
        .execute(conn)?;
    Ok(())
}

pub fn upsert_album(conn: &mut SqliteConnection, row: &Album) -> QueryResult<()> {
    diesel::insert_into(albums::table)
        .values(row)
        .on_conflict(albums::id)
        .do_update()
        .set((
            albums::title.eq(&row.title),
            albums::artist_id.eq(&row.artist_id),
            albums::year.eq(row.year),
            albums::has_cover_art.eq(row.has_cover_art),
            albums::cover_art_path.eq(&row.cover_art_path),
            albums::art_checked.eq(row.art_checked),
        ))
        .execute(conn)?;
    Ok(())
}

pub fn list_albums(
    conn: &mut SqliteConnection,
    library_id: &str,
    offset: i64,
    limit: i64,
) -> QueryResult<Vec<Album>> {
    let album_ids = tracks::table
        .filter(tracks::library_id.eq(library_id))
        .filter(tracks::album_id.is_not_null())
        .select(tracks::album_id.assume_not_null())
        .distinct();
    albums::table
        .filter(albums::id.eq_any(album_ids))
        .order((albums::title.asc(), albums::id.asc()))
        .offset(offset)
        .limit(limit)
        .select(Album::as_select())
        .load(conn)
}

pub fn count_albums(conn: &mut SqliteConnection, library_id: &str) -> QueryResult<i64> {
    let ids: Vec<String> = tracks::table
        .filter(tracks::library_id.eq(library_id))
        .filter(tracks::album_id.is_not_null())
        .select(tracks::album_id.assume_not_null())
        .distinct()
        .load(conn)?;
    Ok(ids.len() as i64)
}

pub fn artwork_lookup_title(conn: &mut SqliteConnection, album: &Album) -> QueryResult<String> {
    #[derive(QueryableByName)]
    struct Lookup {
        #[diesel(sql_type = diesel::sql_types::Nullable<diesel::sql_types::Text>)]
        lookup_title: Option<String>,
    }
    let row = diesel::sql_query("SELECT lookup_title FROM artwork_catalog WHERE album_id=?")
        .bind::<diesel::sql_types::Text, _>(&album.id)
        .get_result::<Lookup>(conn)
        .optional()?;
    Ok(row
        .and_then(|row| row.lookup_title)
        .unwrap_or_else(|| album.title.clone()))
}

pub fn albums_without_cover(conn: &mut SqliteConnection, limit: i64) -> QueryResult<Vec<Album>> {
    albums::table
        .filter(albums::has_cover_art.eq(0))
        .filter(albums::art_checked.eq(0))
        .order(albums::title.asc())
        .limit(limit)
        .select(Album::as_select())
        .load(conn)
}

pub fn set_album_cover(conn: &mut SqliteConnection, id: &str, path: &str) -> QueryResult<()> {
    diesel::update(albums::table.find(id))
        .set((
            albums::cover_art_path.eq(path),
            albums::has_cover_art.eq(1),
            albums::art_checked.eq(1),
        ))
        .execute(conn)?;
    Ok(())
}

/// Mark an album as art-checked (found nothing / not applicable) so startup won't re-query it.
pub fn mark_art_checked(conn: &mut SqliteConnection, id: &str) -> QueryResult<()> {
    diesel::update(albums::table.find(id))
        .set(albums::art_checked.eq(1))
        .execute(conn)?;
    Ok(())
}

/// Reset the art-checked cache so a `fetch-art --retry` re-queries everything.
pub fn reset_art_checked(conn: &mut SqliteConnection) -> QueryResult<usize> {
    diesel::update(albums::table)
        .set(albums::art_checked.eq(0))
        .execute(conn)
}

/// `(album_id, track_count)` for every album — used to find under-populated albums.
pub fn album_track_counts(
    conn: &mut SqliteConnection,
    library_id: &str,
) -> QueryResult<Vec<(String, i64)>> {
    tracks::table
        .filter(tracks::library_id.eq(library_id))
        .filter(tracks::album_id.is_not_null())
        .group_by(tracks::album_id)
        .select((
            tracks::album_id.assume_not_null(),
            diesel::dsl::count_star(),
        ))
        .load(conn)
}

pub fn set_track_album(
    conn: &mut SqliteConnection,
    track_id: &str,
    album_id: &str,
) -> QueryResult<()> {
    diesel::update(tracks::table.find(track_id))
        .set(tracks::album_id.eq(album_id))
        .execute(conn)?;
    Ok(())
}

/// Delete albums that no longer have any tracks (after consolidation).
pub fn delete_empty_albums(conn: &mut SqliteConnection) -> QueryResult<usize> {
    let with_tracks = tracks::table
        .filter(tracks::album_id.is_not_null())
        .select(tracks::album_id.assume_not_null())
        .distinct();
    diesel::delete(albums::table.filter(diesel::dsl::not(albums::id.eq_any(with_tracks))))
        .execute(conn)
}

pub fn count_all_albums(conn: &mut SqliteConnection) -> QueryResult<i64> {
    albums::table.count().get_result(conn)
}

pub fn albums_missing_artist(conn: &mut SqliteConnection) -> QueryResult<Vec<Album>> {
    albums::table
        .filter(albums::artist_id.is_null())
        .select(Album::as_select())
        .load(conn)
}

pub fn set_album_artist(conn: &mut SqliteConnection, id: &str, artist_id: &str) -> QueryResult<()> {
    diesel::update(albums::table.find(id))
        .set(albums::artist_id.eq(artist_id))
        .execute(conn)?;
    Ok(())
}

pub fn clear_album_artist(conn: &mut SqliteConnection, id: &str) -> QueryResult<()> {
    diesel::update(albums::table.find(id))
        .set(albums::artist_id.eq::<Option<&str>>(None))
        .execute(conn)?;
    Ok(())
}

pub fn get_album(conn: &mut SqliteConnection, id: &str) -> QueryResult<Option<Album>> {
    albums::table
        .find(id)
        .select(Album::as_select())
        .first(conn)
        .optional()
}

pub fn list_artists(
    conn: &mut SqliteConnection,
    library_id: &str,
    offset: i64,
    limit: i64,
) -> QueryResult<Vec<Artist>> {
    let album_ids = tracks::table
        .filter(tracks::library_id.eq(library_id))
        .filter(tracks::album_id.is_not_null())
        .select(tracks::album_id.assume_not_null())
        .distinct();
    let artist_ids = albums::table
        .filter(albums::id.eq_any(album_ids))
        .filter(albums::artist_id.is_not_null())
        .select(albums::artist_id.assume_not_null())
        .distinct();
    artists::table
        .filter(artists::id.eq_any(artist_ids))
        .order(artists::name.asc())
        .offset(offset)
        .limit(limit)
        .select(Artist::as_select())
        .load(conn)
}

pub fn count_artists(conn: &mut SqliteConnection, library_id: &str) -> QueryResult<i64> {
    let album_ids = tracks::table
        .filter(tracks::library_id.eq(library_id))
        .filter(tracks::album_id.is_not_null())
        .select(tracks::album_id.assume_not_null())
        .distinct();
    let ids: Vec<String> = albums::table
        .filter(albums::id.eq_any(album_ids))
        .filter(albums::artist_id.is_not_null())
        .select(albums::artist_id.assume_not_null())
        .distinct()
        .load(conn)?;
    Ok(ids.len() as i64)
}

pub fn get_artist(conn: &mut SqliteConnection, id: &str) -> QueryResult<Option<Artist>> {
    artists::table
        .find(id)
        .select(Artist::as_select())
        .first(conn)
        .optional()
}

pub fn albums_for_artist(
    conn: &mut SqliteConnection,
    library_id: &str,
    artist_id: &str,
) -> QueryResult<Vec<Album>> {
    let album_ids = tracks::table
        .filter(tracks::library_id.eq(library_id))
        .filter(tracks::artist_id.eq(artist_id))
        .filter(tracks::album_id.is_not_null())
        .select(tracks::album_id.assume_not_null())
        .distinct();
    albums::table
        .filter(albums::id.eq_any(album_ids))
        .order(albums::year.asc())
        .select(Album::as_select())
        .load(conn)
}

pub fn count_albums_for_artist(
    conn: &mut SqliteConnection,
    library_id: &str,
    artist_id: &str,
) -> QueryResult<i64> {
    let ids: Vec<String> = tracks::table
        .filter(tracks::library_id.eq(library_id))
        .filter(tracks::artist_id.eq(artist_id))
        .filter(tracks::album_id.is_not_null())
        .select(tracks::album_id.assume_not_null())
        .distinct()
        .load(conn)?;
    Ok(ids.len() as i64)
}

// ------------------------------------------------------------------------------ tracks

pub fn upsert_track(conn: &mut SqliteConnection, row: &Track) -> QueryResult<()> {
    diesel::insert_into(tracks::table)
        .values(row)
        .on_conflict(tracks::id)
        .do_update()
        .set(row)
        .execute(conn)?;
    Ok(())
}

pub fn get_track(conn: &mut SqliteConnection, id: &str) -> QueryResult<Option<Track>> {
    tracks::table
        .find(id)
        .select(Track::as_select())
        .first(conn)
        .optional()
}

pub fn track_by_root_path(conn: &mut SqliteConnection, path: &str) -> QueryResult<Option<Track>> {
    tracks::table
        .filter(tracks::root_relative_path.eq(path))
        .select(Track::as_select())
        .first(conn)
        .optional()
}

pub fn track_by_library_root_path(
    conn: &mut SqliteConnection,
    library_id: &str,
    path: &str,
) -> QueryResult<Option<Track>> {
    tracks::table
        .filter(tracks::library_id.eq(library_id))
        .filter(tracks::root_relative_path.eq(path))
        .select(Track::as_select())
        .first(conn)
        .optional()
}

pub fn track_by_library_content_hash(
    conn: &mut SqliteConnection,
    library_id: &str,
    content_hash: &str,
) -> QueryResult<Option<Track>> {
    tracks::table
        .filter(tracks::library_id.eq(library_id))
        .filter(tracks::content_hash.eq(content_hash))
        .select(Track::as_select())
        .first(conn)
        .optional()
}

pub fn set_track_content_hash(
    conn: &mut SqliteConnection,
    track_id: &str,
    content_hash: &str,
) -> QueryResult<usize> {
    diesel::update(tracks::table.find(track_id))
        .set(tracks::content_hash.eq(content_hash))
        .execute(conn)
}

pub fn tracks_for_library(
    conn: &mut SqliteConnection,
    library_id: &str,
) -> QueryResult<Vec<Track>> {
    tracks::table
        .filter(tracks::library_id.eq(library_id))
        .select(Track::as_select())
        .load(conn)
}

pub fn delete_track(conn: &mut SqliteConnection, track_id: &str) -> QueryResult<usize> {
    diesel::delete(tracks::table.find(track_id)).execute(conn)
}

pub fn tracks_for_album(conn: &mut SqliteConnection, album_id: &str) -> QueryResult<Vec<Track>> {
    tracks::table
        .filter(tracks::album_id.eq(album_id))
        .order((tracks::disc_no.asc(), tracks::track_no.asc()))
        .select(Track::as_select())
        .load(conn)
}

pub fn credited_tracks_for_album(
    conn: &mut SqliteConnection,
    id: &str,
) -> QueryResult<Vec<(Track, Option<String>)>> {
    tracks::table
        .left_join(artists::table.on(tracks::artist_id.eq(artists::id.nullable())))
        .filter(tracks::album_id.eq(id))
        .order((
            tracks::disc_no.asc(),
            tracks::track_no.asc(),
            tracks::root_relative_path.asc(),
        ))
        .select((Track::as_select(), artists::name.nullable()))
        .load(conn)
}

pub fn count_tracks_for_album(conn: &mut SqliteConnection, album_id: &str) -> QueryResult<i64> {
    tracks::table
        .filter(tracks::album_id.eq(album_id))
        .count()
        .get_result(conn)
}

pub fn count_tracks(conn: &mut SqliteConnection) -> QueryResult<i64> {
    tracks::table.count().get_result(conn)
}

pub fn search_tracks(
    conn: &mut SqliteConnection,
    library_id: &str,
    query: &str,
    limit: i64,
) -> QueryResult<Vec<Track>> {
    let pattern = format!("%{query}%");
    tracks::table
        .filter(tracks::library_id.eq(library_id))
        .filter(
            tracks::title.like(&pattern).or(tracks::artist_id.eq_any(
                artists::table
                    .filter(artists::name.like(&pattern))
                    .select(artists::id.nullable()),
            )),
        )
        .order(tracks::title.asc())
        .limit(limit)
        .select(Track::as_select())
        .load(conn)
}

pub fn search_albums(
    conn: &mut SqliteConnection,
    library_id: &str,
    query: &str,
    limit: i64,
) -> QueryResult<Vec<Album>> {
    let pattern = format!("%{query}%");
    let matching_artist_ids = artists::table
        .filter(artists::name.like(&pattern))
        .select(artists::id)
        .load::<String>(conn)?;
    let album_ids = tracks::table
        .filter(tracks::library_id.eq(library_id))
        .filter(tracks::album_id.is_not_null())
        .select(tracks::album_id.assume_not_null())
        .distinct();
    albums::table
        .filter(albums::id.eq_any(album_ids))
        .filter(
            albums::title
                .like(pattern)
                .or(albums::artist_id.eq_any(matching_artist_ids)),
        )
        .order(albums::title.asc())
        .limit(limit)
        .select(Album::as_select())
        .load(conn)
}

pub fn search_artists(
    conn: &mut SqliteConnection,
    library_id: &str,
    query: &str,
    limit: i64,
) -> QueryResult<Vec<Artist>> {
    let pattern = format!("%{query}%");
    let artist_ids = tracks::table
        .filter(tracks::library_id.eq(library_id))
        .filter(tracks::artist_id.is_not_null())
        .select(tracks::artist_id.assume_not_null())
        .distinct();
    artists::table
        .filter(artists::id.eq_any(artist_ids))
        .filter(artists::name.like(pattern))
        .order(artists::name.asc())
        .limit(limit)
        .select(Artist::as_select())
        .load(conn)
}

// ------------------------------------------------------------- audiobook progress

pub fn audiobook_progress_for_tracks(
    conn: &mut SqliteConnection,
    account_id: &str,
    track_ids: &[String],
) -> QueryResult<Vec<AudiobookProgress>> {
    audiobook_progress::table
        .filter(audiobook_progress::account_id.eq(account_id))
        .filter(audiobook_progress::track_id.eq_any(track_ids))
        .order(audiobook_progress::updated_at.desc())
        .select(AudiobookProgress::as_select())
        .load(conn)
}

pub fn upsert_audiobook_progress(
    conn: &mut SqliteConnection,
    row: &AudiobookProgress,
) -> QueryResult<()> {
    diesel::insert_into(audiobook_progress::table)
        .values(row)
        .on_conflict((audiobook_progress::account_id, audiobook_progress::track_id))
        .do_update()
        .set((
            audiobook_progress::position_ms.eq(row.position_ms),
            audiobook_progress::completed.eq(row.completed),
            audiobook_progress::updated_at.eq(&row.updated_at),
        ))
        .execute(conn)?;
    Ok(())
}

// -------------------------------------------------------------------- content reports

pub fn insert_content_report(conn: &mut SqliteConnection, row: &ContentReport) -> QueryResult<()> {
    diesel::insert_into(content_reports::table)
        .values(row)
        .execute(conn)?;
    Ok(())
}

pub fn get_content_report(
    conn: &mut SqliteConnection,
    id: &str,
) -> QueryResult<Option<ContentReport>> {
    content_reports::table
        .find(id)
        .select(ContentReport::as_select())
        .first(conn)
        .optional()
}

pub fn list_content_reports(
    conn: &mut SqliteConnection,
    offset: i64,
    limit: i64,
) -> QueryResult<Vec<ContentReport>> {
    content_reports::table
        .order((
            content_reports::created_at.desc(),
            content_reports::id.asc(),
        ))
        .offset(offset)
        .limit(limit)
        .select(ContentReport::as_select())
        .load(conn)
}

pub fn count_content_reports(conn: &mut SqliteConnection) -> QueryResult<i64> {
    content_reports::table.count().get_result(conn)
}

pub fn update_content_report_status(
    conn: &mut SqliteConnection,
    id: &str,
    status: &str,
    resolved_at: Option<&str>,
) -> QueryResult<usize> {
    diesel::update(content_reports::table.find(id))
        .set((
            content_reports::status.eq(status),
            content_reports::resolved_at.eq(resolved_at),
        ))
        .execute(conn)
}

pub fn delete_content_reports_for_target(
    conn: &mut SqliteConnection,
    target_type: &str,
    target_id: &str,
) -> QueryResult<usize> {
    diesel::delete(
        content_reports::table
            .filter(content_reports::target_type.eq(target_type))
            .filter(content_reports::target_id.eq(target_id)),
    )
    .execute(conn)
}

// --------------------------------------------------------------------------- playlists

pub fn list_playlists(conn: &mut SqliteConnection) -> QueryResult<Vec<Playlist>> {
    playlists::table
        .order(playlists::name.asc())
        .select(Playlist::as_select())
        .load(conn)
}

/// Return the given music paths that have a track in the library.
pub fn known_music_paths(
    conn: &mut SqliteConnection,
    paths: &[String],
) -> QueryResult<std::collections::HashSet<String>> {
    let mut known = std::collections::HashSet::new();
    // SQLite limits the number of bound values in one query.
    for chunk in paths.chunks(500) {
        known.extend(
            tracks::table
                .filter(tracks::library_id.eq("lib:music"))
                .filter(tracks::root_relative_path.eq_any(chunk))
                .select(tracks::root_relative_path)
                .load::<String>(conn)?,
        );
    }
    Ok(known)
}

pub fn get_playlist(conn: &mut SqliteConnection, id: &str) -> QueryResult<Option<Playlist>> {
    playlists::table
        .find(id)
        .select(Playlist::as_select())
        .first(conn)
        .optional()
}

pub fn upsert_playlist(conn: &mut SqliteConnection, row: &Playlist) -> QueryResult<()> {
    diesel::insert_into(playlists::table)
        .values(row)
        .on_conflict(playlists::id)
        .do_update()
        .set((
            playlists::name.eq(&row.name),
            playlists::owner.eq(&row.owner),
            playlists::root_relative_path.eq(&row.root_relative_path),
            playlists::visibility.eq(&row.visibility),
        ))
        .execute(conn)?;
    Ok(())
}

pub fn playlists_for_owner(conn: &mut SqliteConnection, owner: &str) -> QueryResult<Vec<Playlist>> {
    playlists::table
        .filter(playlists::owner.eq(owner))
        .select(Playlist::as_select())
        .load(conn)
}

pub fn delete_playlist_row(conn: &mut SqliteConnection, id: &str) -> QueryResult<usize> {
    diesel::delete(playlists::table.find(id)).execute(conn)
}

// ------------------------------------------------------------------- nodes / devices

pub fn ensure_core_node(conn: &mut SqliteConnection, hostname: &str) -> QueryResult<()> {
    let exists: i64 = nodes::table
        .filter(nodes::kind.eq("core"))
        .count()
        .get_result(conn)?;
    if exists == 0 {
        let row = Node {
            id: format!("core:{hostname}"),
            kind: "core".to_string(),
            hostname: hostname.to_string(),
            friendly_name: hostname.to_string(),
            token_sha256: None,
            platform: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            audio_outputs: "none".to_string(),
            last_seen: Some(chrono::Utc::now().to_rfc3339()),
        };
        diesel::insert_into(nodes::table)
            .values(&row)
            .execute(conn)?;
    }
    Ok(())
}

pub fn sync_core_outputs(
    conn: &mut SqliteConnection,
    hostname: &str,
    outputs: &[crate::audio::AudioOutput],
) -> QueryResult<()> {
    let node_id = format!("core:{hostname}");
    diesel::update(nodes::table.find(&node_id))
        .set(nodes::audio_outputs.eq(if outputs.is_empty() { "none" } else { "some" }))
        .execute(conn)?;

    for out in outputs {
        let dev = OutputDevice {
            id: format!("{node_id}:{}", out.os_device_id),
            node_id: node_id.clone(),
            os_device_id: out.os_device_id.clone(),
            friendly_name: out.friendly_name.clone(),
            is_default: i32::from(out.is_default),
            enabled: 1,
        };
        if upsert_device(conn, &dev)? {
            set_device_access(conn, &dev.id, true, &["everyone".to_string()])?;
        }
        create_player(
            conn,
            &Player {
                id: format!("player:{}", dev.id),
                kind: "shared".to_string(),
                output_device_id: Some(dev.id.clone()),
                owner_account_id: None,
                name: format!("{hostname} · {}", dev.friendly_name),
                name_suffix: None,
            },
        )?;
    }

    Ok(())
}

pub fn upsert_node(conn: &mut SqliteConnection, row: &Node) -> QueryResult<()> {
    diesel::insert_into(nodes::table)
        .values(row)
        .on_conflict(nodes::id)
        .do_update()
        .set(row)
        .execute(conn)?;
    Ok(())
}

pub fn list_nodes(conn: &mut SqliteConnection) -> QueryResult<Vec<Node>> {
    nodes::table
        .order(nodes::friendly_name.asc())
        .select(Node::as_select())
        .load(conn)
}

pub fn rename_node(
    conn: &mut SqliteConnection,
    id: &str,
    friendly_name: &str,
) -> QueryResult<usize> {
    diesel::update(nodes::table.find(id))
        .set(nodes::friendly_name.eq(friendly_name))
        .execute(conn)
}

pub fn devices_for_node(
    conn: &mut SqliteConnection,
    node_id: &str,
) -> QueryResult<Vec<OutputDevice>> {
    output_devices::table
        .filter(output_devices::node_id.eq(node_id))
        .select(OutputDevice::as_select())
        .load(conn)
}

pub fn upsert_device(conn: &mut SqliteConnection, row: &OutputDevice) -> QueryResult<bool> {
    let inserted = diesel::insert_into(output_devices::table)
        .values(row)
        .on_conflict(output_devices::id)
        .do_nothing()
        .execute(conn)?;
    if inserted == 0 {
        diesel::update(output_devices::table.find(&row.id))
            .set((
                output_devices::node_id.eq(&row.node_id),
                output_devices::os_device_id.eq(&row.os_device_id),
                output_devices::friendly_name.eq(&row.friendly_name),
                output_devices::is_default.eq(row.is_default),
            ))
            .execute(conn)?;
    }
    Ok(inserted != 0)
}

pub fn rename_device(
    conn: &mut SqliteConnection,
    id: &str,
    friendly_name: &str,
) -> QueryResult<usize> {
    diesel::update(output_devices::table.find(id))
        .set(output_devices::friendly_name.eq(friendly_name))
        .execute(conn)
}

pub fn device_by_id(conn: &mut SqliteConnection, id: &str) -> QueryResult<Option<OutputDevice>> {
    output_devices::table
        .find(id)
        .select(OutputDevice::as_select())
        .first(conn)
        .optional()
}

pub fn set_device_access(
    conn: &mut SqliteConnection,
    id: &str,
    enabled: bool,
    group_ids: &[String],
) -> QueryResult<usize> {
    crate::db::write_transaction(conn, |conn| {
        let changed = diesel::update(output_devices::table.find(id))
            .set(output_devices::enabled.eq(i32::from(enabled)))
            .execute(conn)?;
        diesel::delete(output_device_groups::table.filter(output_device_groups::device_id.eq(id)))
            .execute(conn)?;
        for group_id in group_ids {
            diesel::insert_into(output_device_groups::table)
                .values((
                    output_device_groups::device_id.eq(id),
                    output_device_groups::group_id.eq(group_id),
                ))
                .execute(conn)?;
        }
        Ok(changed)
    })
}

pub fn device_group_ids(conn: &mut SqliteConnection, id: &str) -> QueryResult<Vec<String>> {
    output_device_groups::table
        .filter(output_device_groups::device_id.eq(id))
        .select(output_device_groups::group_id)
        .order(output_device_groups::group_id.asc())
        .load(conn)
}

pub fn device_visible_to(
    conn: &mut SqliteConnection,
    device_id: &str,
    account_id: Option<&str>,
) -> QueryResult<bool> {
    let Some(device) = device_by_id(conn, device_id)? else {
        return Ok(false);
    };
    if device.enabled == 0 {
        return Ok(false);
    }
    let groups = device_group_ids(conn, device_id)?;
    if groups.iter().any(|id| id == "everyone") {
        return Ok(true);
    }
    let Some(account_id) = account_id else {
        return Ok(false);
    };
    let count: i64 = account_access_groups::table
        .filter(account_access_groups::account_id.eq(account_id))
        .filter(account_access_groups::group_id.eq_any(groups))
        .count()
        .get_result(conn)?;
    Ok(count > 0)
}

// ----------------------------------------------------------------------------- access groups / satellite credentials

pub fn list_access_groups(conn: &mut SqliteConnection) -> QueryResult<Vec<AccessGroup>> {
    access_groups::table
        .order(access_groups::name.asc())
        .select(AccessGroup::as_select())
        .load(conn)
}

pub fn create_access_group(conn: &mut SqliteConnection, row: &AccessGroup) -> QueryResult<()> {
    diesel::insert_into(access_groups::table)
        .values(row)
        .execute(conn)?;
    Ok(())
}

pub fn delete_access_group(conn: &mut SqliteConnection, id: &str) -> QueryResult<usize> {
    diesel::delete(access_groups::table.find(id)).execute(conn)
}

pub fn group_member_ids(conn: &mut SqliteConnection, id: &str) -> QueryResult<Vec<String>> {
    account_access_groups::table
        .filter(account_access_groups::group_id.eq(id))
        .select(account_access_groups::account_id)
        .order(account_access_groups::account_id.asc())
        .load(conn)
}

pub fn set_group_members(
    conn: &mut SqliteConnection,
    id: &str,
    account_ids: &[String],
) -> QueryResult<()> {
    crate::db::write_transaction(conn, |conn| {
        diesel::delete(account_access_groups::table.filter(account_access_groups::group_id.eq(id)))
            .execute(conn)?;
        for account_id in account_ids {
            diesel::insert_into(account_access_groups::table)
                .values((
                    account_access_groups::group_id.eq(id),
                    account_access_groups::account_id.eq(account_id),
                ))
                .execute(conn)?;
        }
        Ok(())
    })
}

pub fn satellite_for_hash(
    conn: &mut SqliteConnection,
    hash: &str,
) -> QueryResult<Option<SatelliteToken>> {
    satellite_tokens::table
        .filter(satellite_tokens::token_sha256.eq(hash))
        .select(SatelliteToken::as_select())
        .first(conn)
        .optional()
}

pub fn satellite_by_id(
    conn: &mut SqliteConnection,
    id: &str,
) -> QueryResult<Option<SatelliteToken>> {
    satellite_tokens::table
        .find(id)
        .select(SatelliteToken::as_select())
        .first(conn)
        .optional()
}

pub fn list_satellites(conn: &mut SqliteConnection) -> QueryResult<Vec<SatelliteToken>> {
    satellite_tokens::table
        .order(satellite_tokens::name.asc())
        .select(SatelliteToken::as_select())
        .load(conn)
}

pub fn satellite_group_ids(conn: &mut SqliteConnection, id: &str) -> QueryResult<Vec<String>> {
    satellite_token_groups::table
        .filter(satellite_token_groups::satellite_id.eq(id))
        .select(satellite_token_groups::group_id)
        .order(satellite_token_groups::group_id.asc())
        .load(conn)
}

pub fn create_satellite(
    conn: &mut SqliteConnection,
    row: &SatelliteToken,
    group_ids: &[String],
) -> QueryResult<()> {
    crate::db::write_transaction(conn, |conn| {
        diesel::insert_into(satellite_tokens::table)
            .values(row)
            .execute(conn)?;
        for group_id in group_ids {
            diesel::insert_into(satellite_token_groups::table)
                .values((
                    satellite_token_groups::satellite_id.eq(&row.id),
                    satellite_token_groups::group_id.eq(group_id),
                ))
                .execute(conn)?;
        }
        Ok(())
    })
}

pub fn delete_satellite(conn: &mut SqliteConnection, id: &str) -> QueryResult<usize> {
    diesel::delete(satellite_tokens::table.find(id)).execute(conn)
}

// ----------------------------------------------------------------------------- players

pub fn list_players(conn: &mut SqliteConnection, kind: Option<&str>) -> QueryResult<Vec<Player>> {
    let mut q = players::table.into_boxed();
    if let Some(k) = kind {
        q = q.filter(players::kind.eq(k.to_string()));
    }
    q.order(players::name.asc())
        .select(Player::as_select())
        .load(conn)
}

pub fn get_player(conn: &mut SqliteConnection, id: &str) -> QueryResult<Option<Player>> {
    players::table
        .find(id)
        .select(Player::as_select())
        .first(conn)
        .optional()
}

pub fn player_for_device(
    conn: &mut SqliteConnection,
    device_id: &str,
) -> QueryResult<Option<Player>> {
    players::table
        .filter(players::output_device_id.eq(device_id))
        .select(Player::as_select())
        .first(conn)
        .optional()
}

pub fn create_player(conn: &mut SqliteConnection, row: &Player) -> QueryResult<()> {
    diesel::insert_into(players::table)
        .values(row)
        .on_conflict(players::id)
        .do_update()
        .set(row)
        .execute(conn)?;
    Ok(())
}

pub fn delete_player(conn: &mut SqliteConnection, id: &str) -> QueryResult<usize> {
    diesel::delete(players::table.find(id)).execute(conn)
}

pub fn player_name_taken(conn: &mut SqliteConnection, name: &str) -> QueryResult<bool> {
    let n: i64 = players::table
        .filter(players::name.eq(name))
        .count()
        .get_result(conn)?;
    Ok(n > 0)
}

// ---------------------------------------------------------------------- browser share access

/// `everyone` when the share has no access row.
pub fn share_access(conn: &mut SqliteConnection, player_id: &str) -> QueryResult<String> {
    Ok(player_share_access::table
        .find(player_id)
        .select(player_share_access::access)
        .first::<String>(conn)
        .optional()?
        .unwrap_or_else(|| "everyone".to_string()))
}

pub fn share_account_ids(conn: &mut SqliteConnection, player_id: &str) -> QueryResult<Vec<String>> {
    player_share_accounts::table
        .filter(player_share_accounts::player_id.eq(player_id))
        .select(player_share_accounts::account_id)
        .load(conn)
}

pub fn share_includes_account(
    conn: &mut SqliteConnection,
    player_id: &str,
    account_id: &str,
) -> QueryResult<bool> {
    let n: i64 = player_share_accounts::table
        .filter(player_share_accounts::player_id.eq(player_id))
        .filter(player_share_accounts::account_id.eq(account_id))
        .count()
        .get_result(conn)?;
    Ok(n > 0)
}

/// Replace a share's access mode and its selected accounts in one transaction.
pub fn set_share_access(
    conn: &mut SqliteConnection,
    player_id: &str,
    access: &str,
    account_ids: &[String],
) -> QueryResult<()> {
    crate::db::write_transaction(conn, |conn| {
        diesel::insert_into(player_share_access::table)
            .values((
                player_share_access::player_id.eq(player_id),
                player_share_access::access.eq(access),
            ))
            .on_conflict(player_share_access::player_id)
            .do_update()
            .set(player_share_access::access.eq(access))
            .execute(conn)?;
        diesel::delete(
            player_share_accounts::table.filter(player_share_accounts::player_id.eq(player_id)),
        )
        .execute(conn)?;
        for account_id in account_ids {
            diesel::insert_into(player_share_accounts::table)
                .values((
                    player_share_accounts::player_id.eq(player_id),
                    player_share_accounts::account_id.eq(account_id),
                ))
                .on_conflict_do_nothing()
                .execute(conn)?;
        }
        Ok(())
    })
}

/// Remove an account from every share that `owner_account_id` owns.
pub fn remove_account_from_owned_shares(
    conn: &mut SqliteConnection,
    owner_account_id: &str,
    account_id: &str,
) -> QueryResult<usize> {
    let owned = players::table
        .filter(players::owner_account_id.eq(owner_account_id))
        .select(players::id);
    diesel::delete(
        player_share_accounts::table
            .filter(player_share_accounts::account_id.eq(account_id))
            .filter(player_share_accounts::player_id.eq_any(owned)),
    )
    .execute(conn)
}

pub fn get_state(
    conn: &mut SqliteConnection,
    player_id: &str,
) -> QueryResult<Option<PlayerStateRow>> {
    player_state::table
        .find(player_id)
        .select(PlayerStateRow::as_select())
        .first(conn)
        .optional()
}

pub fn upsert_state(conn: &mut SqliteConnection, row: &PlayerStateRow) -> QueryResult<()> {
    diesel::insert_into(player_state::table)
        .values(row)
        .on_conflict(player_state::player_id)
        .do_update()
        .set(row)
        .execute(conn)?;
    Ok(())
}

pub fn queue_items(conn: &mut SqliteConnection, player_id: &str) -> QueryResult<Vec<QueueItem>> {
    player_queue_items::table
        .filter(player_queue_items::player_id.eq(player_id))
        .order(player_queue_items::position.asc())
        .select(QueueItem::as_select())
        .load(conn)
}

/// Replace a player's whole queue with an ordered list of track ids.
pub fn set_queue(
    conn: &mut SqliteConnection,
    player_id: &str,
    track_ids: &[String],
) -> QueryResult<()> {
    let entries = track_ids
        .iter()
        .cloned()
        .map(|track_id| (None, track_id))
        .collect::<Vec<_>>();
    set_queue_entries(conn, player_id, &entries)
}

/// Replace a player's queue while retaining stable ids for existing entries.
pub fn set_queue_entries(
    conn: &mut SqliteConnection,
    player_id: &str,
    entries: &[(Option<i32>, String)],
) -> QueryResult<()> {
    crate::db::write_transaction(conn, |conn| {
        diesel::delete(
            player_queue_items::table.filter(player_queue_items::player_id.eq(player_id)),
        )
        .execute(conn)?;
        for (i, (id, track_id)) in entries.iter().enumerate() {
            let row = NewQueueItem {
                id: *id,
                player_id: player_id.to_string(),
                track_id: track_id.clone(),
                position: i as i32,
            };
            diesel::insert_into(player_queue_items::table)
                .values(&row)
                .execute(conn)?;
        }
        Ok(())
    })
}

pub fn save_player_undo(
    conn: &mut SqliteConnection,
    state: &PlayerStateRow,
    queue: &[QueueItem],
) -> QueryResult<()> {
    crate::db::write_transaction(conn, |conn| {
        let saved = PlayerUndoState {
            player_id: state.player_id.clone(),
            status: state.status.clone(),
            current_queue_item_id: state.current_queue_item_id,
            position_ms: state.position_ms,
            playback_id: state.playback_id.clone(),
            error: state.error.clone(),
            listener_account_id: state.listener_account_id.clone(),
        };
        diesel::insert_into(player_undo_state::table)
            .values(&saved)
            .on_conflict(player_undo_state::player_id)
            .do_update()
            .set(&saved)
            .execute(conn)?;
        diesel::delete(
            player_undo_queue_items::table
                .filter(player_undo_queue_items::player_id.eq(&state.player_id)),
        )
        .execute(conn)?;
        for item in queue {
            diesel::insert_into(player_undo_queue_items::table)
                .values(PlayerUndoQueueItem {
                    player_id: state.player_id.clone(),
                    queue_item_id: item.id,
                    track_id: item.track_id.clone(),
                    position: item.position,
                })
                .execute(conn)?;
        }
        Ok(())
    })
}

pub fn player_undo_state(
    conn: &mut SqliteConnection,
    player_id: &str,
) -> QueryResult<Option<PlayerUndoState>> {
    player_undo_state::table
        .find(player_id)
        .select(PlayerUndoState::as_select())
        .first(conn)
        .optional()
}

pub fn player_undo_queue(
    conn: &mut SqliteConnection,
    player_id: &str,
) -> QueryResult<Vec<PlayerUndoQueueItem>> {
    player_undo_queue_items::table
        .filter(player_undo_queue_items::player_id.eq(player_id))
        .order(player_undo_queue_items::position.asc())
        .select(PlayerUndoQueueItem::as_select())
        .load(conn)
}

pub fn clear_player_undo(conn: &mut SqliteConnection, player_id: &str) -> QueryResult<()> {
    crate::db::write_transaction(conn, |conn| {
        diesel::delete(
            player_undo_queue_items::table.filter(player_undo_queue_items::player_id.eq(player_id)),
        )
        .execute(conn)?;
        diesel::delete(player_undo_state::table.find(player_id)).execute(conn)?;
        Ok(())
    })
}

pub fn insert_listen(
    conn: &mut SqliteConnection,
    account_id: &str,
    track_id: &str,
) -> QueryResult<usize> {
    diesel::insert_into(listens::table)
        .values((
            listens::account_id.eq(account_id),
            listens::track_id.eq(track_id),
        ))
        .execute(conn)
}
