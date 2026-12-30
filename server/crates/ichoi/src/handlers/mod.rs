//! Handler implementations: the generated CSIL service traits wired to the store.
//!
//! Request/response operations are DB-backed. Player subscriptions publish authoritative
//! state, and node sessions report output facts and receive playback directives.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use libichoi::csil::services::*;
use libichoi::csil::types::*;
use rand::Rng;
use sha2::{Digest, Sha256};
use tokio::sync::mpsc::UnboundedSender;

use crate::config::Config;
use crate::db::{models, store, SqlitePool};
use crate::{auth, media};

type Subscriber = (u64, UnboundedSender<Vec<u8>>);
type SubscriberMap = Arc<Mutex<HashMap<String, Vec<Subscriber>>>>;

/// Live pub/sub for shared-player state (§6.5): connections subscribe to a player and get a
/// pushed `PlayerState` frame whenever anyone controls it. Cheap in-memory fan-out.
#[derive(Clone, Default)]
pub struct SubHub {
    inner: SubscriberMap,
}

impl SubHub {
    pub fn new() -> SubHub {
        SubHub::default()
    }

    pub fn subscribe(&self, player_id: String, conn_id: u64, tx: UnboundedSender<Vec<u8>>) {
        let mut map = self.inner.lock().unwrap();
        let list = map.entry(player_id).or_default();
        list.retain(|(c, _)| *c != conn_id);
        list.push((conn_id, tx));
    }

    pub fn unsubscribe_conn(&self, conn_id: u64) {
        let mut map = self.inner.lock().unwrap();
        map.retain(|_, list| {
            list.retain(|(c, _)| *c != conn_id);
            !list.is_empty()
        });
    }

    pub fn unsubscribe(&self, player_id: &str, conn_id: u64) {
        let mut map = self.inner.lock().unwrap();
        if let Some(list) = map.get_mut(player_id) {
            list.retain(|(c, _)| *c != conn_id);
            if list.is_empty() {
                map.remove(player_id);
            }
        }
    }

    pub fn publish(&self, player_id: &str, frame: &[u8]) {
        let delivered = {
            let map = self.inner.lock().unwrap();
            let mut delivered = 0;
            if let Some(list) = map.get(player_id) {
                for (_, tx) in list {
                    if tx.send(frame.to_vec()).is_ok() {
                        delivered += 1;
                    }
                }
            }
            delivered
        };
        log::info!("player state event sent: player={player_id} clients={delivered}");
    }

    pub fn drop_player(&self, player_id: &str) {
        if let Ok(mut map) = self.inner.lock() {
            map.remove(player_id);
        }
    }
}

/// Live directive channels to satellite nodes. A satellite opens `NodeService.session` for
/// each player it owns; core controls publish encoded `NodeDirective` payloads here.
#[derive(Clone, Default)]
pub struct NodeHub {
    inner: SubscriberMap,
}

impl NodeHub {
    pub fn new() -> NodeHub {
        NodeHub::default()
    }

    pub fn subscribe(&self, player_id: String, conn_id: u64, tx: UnboundedSender<Vec<u8>>) -> bool {
        let mut map = self.inner.lock().unwrap();
        let list = map.entry(player_id).or_default();
        let was_present = !list.is_empty();
        list.retain(|(c, _)| *c != conn_id);
        list.push((conn_id, tx));
        !was_present
    }

    pub fn unsubscribe_conn(&self, conn_id: u64) -> bool {
        let mut map = self.inner.lock().unwrap();
        let before = map.values().filter(|list| !list.is_empty()).count();
        map.retain(|_, list| {
            list.retain(|(c, _)| *c != conn_id);
            !list.is_empty()
        });
        before != map.len()
    }

    pub fn publish(&self, player_id: &str, payload: Vec<u8>) {
        let delivered = {
            let map = self.inner.lock().unwrap();
            let mut delivered = 0;
            if let Some(list) = map.get(player_id) {
                for (_, tx) in list {
                    if tx.send(payload.clone()).is_ok() {
                        delivered += 1;
                    }
                }
            }
            delivered
        };
        log::info!("node directive sent: player={player_id} outputs={delivered}");
    }

    pub fn is_present(&self, player_id: &str) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|map| map.get(player_id).map(|listeners| !listeners.is_empty()))
            .unwrap_or(false)
    }

    pub fn drop_player(&self, player_id: &str) {
        if let Ok(mut map) = self.inner.lock() {
            map.remove(player_id);
        }
    }
}

/// Whether a live output can actually make sound right now (§6.4). A browser satellite is
/// registered, listed and controllable long before its autoplay policy lets it play, so it
/// reports `audio_blocked` and controllers can warn instead of sending music into silence.
/// A native node never reports it.
///
/// Keyed by player id, and read only for players the `NodeHub` reports as present. A
/// satellite that disappears is dropped from the listing entirely, so an entry left behind
/// by a closed socket is never shown; the satellite reports its state again on reconnect.
#[derive(Clone, Default)]
pub struct OutputHealth {
    inner: Arc<Mutex<HashMap<String, bool>>>,
}

impl OutputHealth {
    pub fn new() -> OutputHealth {
        OutputHealth::default()
    }

    pub fn set_blocked(&self, player_id: &str, blocked: bool) -> bool {
        if let Ok(mut map) = self.inner.lock() {
            let was_blocked = map.get(player_id).copied().unwrap_or(false);
            if blocked {
                map.insert(player_id.to_string(), true);
            } else {
                map.remove(player_id);
            }
            return was_blocked != blocked;
        }
        false
    }

    pub fn is_blocked(&self, player_id: &str) -> bool {
        self.inner
            .lock()
            .ok()
            .is_some_and(|map| map.get(player_id).copied().unwrap_or(false))
    }

    pub fn clear(&self, player_id: &str) {
        if let Ok(mut map) = self.inner.lock() {
            map.remove(player_id);
        }
    }
}

/// Live output presence (§6): which connections are acting as the OUTPUT (speaker) for a
/// shared device. A shared device is "live" — listed and controllable — only while at least
/// one connection owns its output. This reconciles the persisted device rows against the
/// browsers actually attached to the server, so a device orphaned by a refresh stops
/// pretending to play until its owner reconnects and re-claims it.
#[derive(Clone, Default)]
pub struct Presence {
    inner: Arc<Mutex<HashMap<String, HashSet<u64>>>>,
}

impl Presence {
    pub fn new() -> Presence {
        Presence::default()
    }

    /// Register `conn_id` as an output for `player_id` (via a successful EnableShare claim).
    pub fn attach(&self, player_id: String, conn_id: u64) -> bool {
        let mut map = self.inner.lock().unwrap();
        let set = map.entry(player_id).or_default();
        let was_present = !set.is_empty();
        set.insert(conn_id);
        !was_present
    }

    /// Drop a connection from every device it was outputting (on socket close).
    pub fn detach_conn(&self, conn_id: u64) -> bool {
        let mut map = self.inner.lock().unwrap();
        let before = map.len();
        map.retain(|_, set| {
            set.remove(&conn_id);
            !set.is_empty()
        });
        before != map.len()
    }

    pub fn is_present(&self, player_id: &str) -> bool {
        self.inner
            .lock()
            .unwrap()
            .get(player_id)
            .is_some_and(|s| !s.is_empty())
    }

    pub fn drop_player(&self, player_id: &str) {
        if let Ok(mut map) = self.inner.lock() {
            map.remove(player_id);
        }
    }
}

/// One authenticated invalidation stream per connection. Events contain no resource ids or
/// records. Each client retrieves its authorized view again and computes its own semantic diff.
#[derive(Clone, Default)]
pub struct ChangeHub {
    subscribers: Arc<Mutex<HashMap<u64, UnboundedSender<Vec<u8>>>>>,
    revision: Arc<AtomicU64>,
}

impl ChangeHub {
    pub fn subscribe(&self, conn_id: u64, tx: UnboundedSender<Vec<u8>>) {
        self.subscribers.lock().unwrap().insert(conn_id, tx);
    }

    pub fn unsubscribe(&self, conn_id: u64) {
        self.subscribers.lock().unwrap().remove(&conn_id);
    }

    pub fn publish(&self, topic: ChangeTopic) {
        let revision = self.revision.fetch_add(1, Ordering::Relaxed) + 1;
        let topic_name = format!("{topic:?}");
        let frame = crate::transport::data_change_frame(&DataChange { topic, revision });
        let subscribers = if let Ok(mut subscribers) = self.subscribers.lock() {
            subscribers.retain(|_, tx| tx.send(frame.clone()).is_ok());
            Some(subscribers.len())
        } else {
            None
        };
        if let Some(subscribers) = subscribers {
            log::info!(
                "data change event sent: topic={topic_name} revision={revision} clients={subscribers}"
            );
        }
    }
}

/// Who is calling, resolved from the transport `$hello` (pre-alpha: usually Anonymous).
#[derive(Debug, Clone)]
pub enum Identity {
    Anonymous,
    User { account_id: String, role: String },
    Node { node_id: String },
}

/// Per-call context.
#[derive(Debug, Clone)]
pub struct Ctx {
    pub identity: Identity,
    pub allow_guest: bool,
}

/// The application: shared state behind every handler.
#[derive(Clone)]
pub struct App {
    pub pool: SqlitePool,
    pub config: Arc<Config>,
    pub subs: SubHub,
    pub presence: Presence,
    pub nodes: NodeHub,
    pub changes: ChangeHub,
    pub output_health: OutputHealth,
    pub scan_running: Arc<AtomicBool>,
    pub(crate) art_retry_pending: Arc<AtomicBool>,
    pub imports: crate::federation::ImportHub,
    pub artwork_worker: Arc<crate::artwork::ArtworkWorker>,
    pub local_rp: Option<crate::auth::local_rp::DynBackend>,
    pub regular_rp: Option<crate::auth::regular_rp::DynBackend>,
}

impl App {
    pub fn new(pool: SqlitePool, config: Arc<Config>) -> App {
        let local_rp = if config.linkkeys_local_rp {
            Some(Arc::new(
                crate::auth::local_rp::SdkBackend::load(&pool)
                    .expect("validated local RP configuration must have an initialized identity"),
            ) as crate::auth::local_rp::DynBackend)
        } else {
            None
        };
        let regular_rp = if config.linkkeys_rp {
            Some(Arc::new(
                crate::auth::regular_rp::RpcBackend::from_config(&config)
                    .expect("validated regular RP configuration"),
            ) as crate::auth::regular_rp::DynBackend)
        } else {
            None
        };
        App {
            artwork_worker: Arc::new(crate::artwork::ArtworkWorker::new(
                config.artwork_cache_mb * 1_000_000,
            )),
            pool,
            config,
            subs: SubHub::new(),
            presence: Presence::new(),
            nodes: NodeHub::new(),
            changes: ChangeHub::default(),
            output_health: OutputHealth::new(),
            scan_running: Arc::new(AtomicBool::new(false)),
            art_retry_pending: Arc::new(AtomicBool::new(false)),
            imports: crate::federation::ImportHub::default(),
            local_rp,
            regular_rp,
        }
    }

    pub fn with_local_rp_backend(mut self, backend: crate::auth::local_rp::DynBackend) -> App {
        self.local_rp = Some(backend);
        self
    }

    pub fn with_regular_rp_backend(mut self, backend: crate::auth::regular_rp::DynBackend) -> App {
        self.regular_rp = Some(backend);
        self
    }

    fn conn(&self) -> Result<crate::db::PooledConn, ServiceError> {
        self.pool.get().map_err(internal)
    }
}

// ------------------------------------------------------------------ error helpers

fn err(code: i64, message: impl Into<String>) -> ServiceError {
    ServiceError {
        code,
        message: message.into(),
    }
}
fn internal<E: std::fmt::Display>(e: E) -> ServiceError {
    err(500, format!("internal: {e}"))
}
fn db<T>(r: diesel::QueryResult<T>) -> Result<T, ServiceError> {
    r.map_err(internal)
}

enum PlayerTxnError {
    Database(diesel::result::Error),
    Service(ServiceError),
}

impl From<diesel::result::Error> for PlayerTxnError {
    fn from(error: diesel::result::Error) -> Self {
        Self::Database(error)
    }
}

impl From<ServiceError> for PlayerTxnError {
    fn from(error: ServiceError) -> Self {
        Self::Service(error)
    }
}

fn player_txn_error(error: PlayerTxnError) -> ServiceError {
    match error {
        PlayerTxnError::Database(error) => internal(error),
        PlayerTxnError::Service(error) => error,
    }
}

fn require_admin_or_guest_instance(
    ctx: &Ctx,
    conn: &mut diesel::sqlite::SqliteConnection,
    zero_account_guest_access: bool,
) -> Result<(), ServiceError> {
    match &ctx.identity {
        Identity::User { role, .. } if role == "admin" => Ok(()),
        Identity::Anonymous
            if zero_account_guest_access && db(store::count_accounts(conn))? == 0 =>
        {
            Ok(())
        }
        Identity::Anonymous => Err(err(401, "admin authentication required")),
        _ => Err(err(403, "admin role required")),
    }
}

fn require_export_or_guest_instance(
    ctx: &Ctx,
    conn: &mut diesel::sqlite::SqliteConnection,
    zero_account_guest_access: bool,
) -> Result<(), ServiceError> {
    match &ctx.identity {
        Identity::User { role, .. } if role == "admin" || role == "member" => Ok(()),
        Identity::Anonymous
            if zero_account_guest_access && db(store::count_accounts(conn))? == 0 =>
        {
            Ok(())
        }
        Identity::Anonymous => Err(err(401, "authentication required to copy media")),
        _ => Err(err(403, "this account cannot copy media")),
    }
}

fn content_hash(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

fn safe_import_path(value: &str) -> Result<PathBuf, ServiceError> {
    if value.is_empty() || value.len() > 1024 || value.contains('\\') || value.contains('\0') {
        return Err(err(400, "invalid import path"));
    }
    let path = Path::new(value);
    if path.is_absolute()
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(err(400, "import path must stay inside the library"));
    }
    Ok(path.to_path_buf())
}

fn setting_enabled(
    conn: &mut diesel::sqlite::SqliteConnection,
    key: &str,
) -> Result<bool, ServiceError> {
    Ok(matches!(
        db(store::get_setting(conn, key))?.as_deref(),
        Some("1") | Some("true") | Some("yes") | Some("on")
    ))
}

/// Admin setting for the access a new account-owned browser share starts with.
const SHARE_DEFAULT_ACCESS_SETTING: &str = "share_default_access";

/// Whether `identity` may see and control a browser share that `owner` owns. `everyone`
/// admits every signed-in account; `selected` admits only the listed accounts. The owner
/// always has access, and an account the owner blocked never has access.
fn owned_share_allows(
    conn: &mut diesel::sqlite::SqliteConnection,
    player_id: &str,
    owner: &str,
    identity: &Identity,
) -> Result<bool, ServiceError> {
    let Identity::User { account_id, .. } = identity else {
        return Ok(false);
    };
    if account_id == owner {
        return Ok(true);
    }
    if db(store::account_is_blocked(conn, owner, account_id))? {
        return Ok(false);
    }
    Ok(match db(store::share_access(conn, player_id))?.as_str() {
        "selected" => db(store::share_includes_account(conn, player_id, account_id))?,
        _ => true,
    })
}

// ------------------------------------------------------------------ enum mapping

fn to_role(s: &str) -> Role {
    match s {
        "admin" => Role::Admin,
        "guest" => Role::Guest,
        _ => Role::Member,
    }
}
fn role_str(r: &Role) -> &'static str {
    match r {
        Role::Admin => "admin",
        Role::Member => "member",
        Role::Guest => "guest",
    }
}
fn to_codec(s: &str) -> Codec {
    match s {
        "aac" => Codec::Aac,
        "vorbis" => Codec::Vorbis,
        "flac" => Codec::Flac,
        "alac" => Codec::Alac,
        "opus" => Codec::Opus,
        "wav" => Codec::Wav,
        "wma" => Codec::Wma,
        _ => Codec::Mp3,
    }
}
fn to_status(s: &str) -> PlayerStatus {
    match s {
        "playing" => PlayerStatus::Playing,
        "paused" => PlayerStatus::Paused,
        _ => PlayerStatus::Stopped,
    }
}
fn status_str(s: &PlayerStatus) -> &'static str {
    match s {
        PlayerStatus::Playing => "playing",
        PlayerStatus::Paused => "paused",
        PlayerStatus::Stopped => "stopped",
    }
}
fn node_event_str(event: &NodeEvent) -> &'static str {
    match event {
        NodeEvent::Ready => "ready",
        NodeEvent::State => "state",
        NodeEvent::Completed => "completed",
        NodeEvent::Failed => "failed",
    }
}
fn player_command_str(command: &PlayerCommand) -> &'static str {
    match command {
        PlayerCommand::Variant0(_) => "enqueue",
        PlayerCommand::Variant1(_) => "enqueue-next",
        PlayerCommand::Variant2(_) => "remove",
        PlayerCommand::Variant3(_) => "remove-item",
        PlayerCommand::Variant4(_) => "reorder",
        PlayerCommand::Variant5(_) => "move-item",
        PlayerCommand::Variant6(_) => "clear",
        PlayerCommand::Variant7(_) => "play",
        PlayerCommand::Variant8(_) => "replace-and-play",
        PlayerCommand::Variant9(_) => "pause",
        PlayerCommand::Variant10(_) => "next",
        PlayerCommand::Variant11(_) => "previous",
        PlayerCommand::Variant12(_) => "seek",
        PlayerCommand::Variant13(_) => "volume",
        PlayerCommand::Variant14(_) => "set-repeat",
        PlayerCommand::Variant15(_) => "set-shuffle",
        PlayerCommand::Variant16(_) => "undo",
        PlayerCommand::Variant17(_) => "playback-completed",
        PlayerCommand::Variant18(_) => "playback-failed",
        PlayerCommand::Variant19(_) => "playback-state",
    }
}
fn node_directive_str(directive: &NodeDirective) -> &'static str {
    match directive {
        NodeDirective::Variant0(_) => "load",
        NodeDirective::Variant1(_) => "pause",
        NodeDirective::Variant2(_) => "resume",
        NodeDirective::Variant3(_) => "stop",
        NodeDirective::Variant4(_) => "volume",
    }
}
fn to_repeat_mode(s: &str) -> RepeatMode {
    match s {
        "all" => RepeatMode::All,
        "one" => RepeatMode::One,
        _ => RepeatMode::Off,
    }
}
fn repeat_mode_str(mode: &RepeatMode) -> &'static str {
    match mode {
        RepeatMode::Off => "off",
        RepeatMode::All => "all",
        RepeatMode::One => "one",
    }
}
fn parse_dt(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

// ------------------------------------------------------------------ model mapping

fn map_account(
    conn: &mut diesel::SqliteConnection,
    a: models::Account,
) -> Result<Account, ServiceError> {
    Ok(Account {
        can_edit_library: Some(db(crate::artwork::can_edit(conn, &a.id))?),
        id: a.id,
        handle: a.handle,
        display_name: a.display_name,
        role: to_role(&a.role),
        created_at: parse_dt(&a.created_at),
    })
}

fn content_report_target_type_str(value: &ContentReportTargetType) -> &'static str {
    match value {
        ContentReportTargetType::Playlist => "playlist",
        ContentReportTargetType::Account => "account",
    }
}

fn content_report_reason_str(value: &ContentReportReason) -> &'static str {
    match value {
        ContentReportReason::ObjectionableContent => "objectionable-content",
        ContentReportReason::Harassment => "harassment",
        ContentReportReason::Spam => "spam",
        ContentReportReason::Other => "other",
    }
}

fn content_report_status_str(value: &ContentReportStatus) -> &'static str {
    match value {
        ContentReportStatus::Open => "open",
        ContentReportStatus::Resolved => "resolved",
        ContentReportStatus::Dismissed => "dismissed",
    }
}

fn map_content_report(row: models::ContentReport) -> ContentReport {
    ContentReport {
        id: row.id,
        reporter_account_id: row.reporter_account_id,
        target_type: match row.target_type.as_str() {
            "account" => ContentReportTargetType::Account,
            _ => ContentReportTargetType::Playlist,
        },
        target_id: row.target_id,
        reason: match row.reason.as_str() {
            "objectionable-content" => ContentReportReason::ObjectionableContent,
            "harassment" => ContentReportReason::Harassment,
            "other" => ContentReportReason::Other,
            _ => ContentReportReason::Spam,
        },
        details: row.details,
        status: match row.status.as_str() {
            "resolved" => ContentReportStatus::Resolved,
            "dismissed" => ContentReportStatus::Dismissed,
            _ => ContentReportStatus::Open,
        },
        created_at: parse_dt(&row.created_at),
        resolved_at: row.resolved_at.as_deref().map(parse_dt),
    }
}

fn map_trusted_identity(row: models::LinkkeysTrustedIdentity) -> TrustedIdentity {
    TrustedIdentity {
        domain: row.domain,
        handle: (!row.handle.is_empty()).then_some(row.handle),
        source: row.source,
        created_at: parse_dt(&row.created_at),
    }
}

pub(crate) fn track_from_model(t: &models::Track) -> Track {
    Track {
        id: t.id.clone(),
        library: if t.library_id == "lib:audiobook" {
            Library::Audiobook
        } else {
            Library::Music
        },
        title: t.title.clone(),
        artist_id: t.artist_id.clone(),
        artist_name: None,
        album_id: t.album_id.clone(),
        album_title: None,
        track_no: t.track_no.map(|n| n as u64),
        disc_no: t.disc_no.map(|n| n as u64),
        duration_ms: t.duration_ms.max(0) as u64,
        codec: to_codec(&t.codec),
        bitrate_kbps: t.bitrate_kbps.map(|n| n as u64),
        sample_rate: t.sample_rate.max(0) as u64,
        channels: t.channels.max(0) as u64,
        bit_depth: t.bit_depth.map(|n| n as u64),
        root_relative_path: t.root_relative_path.clone(),
        content_hash: t.content_hash.clone(),
    }
}

fn map_track(t: &models::Track) -> Track {
    track_from_model(t)
}

fn map_search_track(
    conn: &mut diesel::SqliteConnection,
    model: &models::Track,
) -> Result<Track, ServiceError> {
    let mut track = map_track(model);
    track.artist_name = model
        .artist_id
        .as_deref()
        .map(|id| db(store::get_artist(conn, id)))
        .transpose()?
        .flatten()
        .map(|artist| artist.name);
    track.album_title = model
        .album_id
        .as_deref()
        .map(|id| db(store::get_album(conn, id)))
        .transpose()?
        .flatten()
        .map(|album| album.title);
    Ok(track)
}

fn transfer_owner(ctx: &Ctx) -> String {
    match &ctx.identity {
        Identity::User { account_id, .. } => format!("user:{account_id}"),
        Identity::Node { node_id } => format!("node:{node_id}"),
        Identity::Anonymous => "anonymous".to_string(),
    }
}

fn map_album(
    conn: &mut diesel::SqliteConnection,
    library_id: &str,
    a: &models::Album,
) -> Result<Album, ServiceError> {
    let library_tracks = db(store::tracks_for_album(conn, &a.id))?
        .into_iter()
        .filter(|track| track.library_id == library_id)
        .collect::<Vec<_>>();
    let track_count = library_tracks.len() as i64;
    let artist_name = if let Some(artist_id) = a.artist_id.as_deref() {
        db(store::get_artist(conn, artist_id))?.map(|artist| artist.name)
    } else {
        let artist_ids = library_tracks
            .iter()
            .filter_map(|track| track.artist_id.as_deref())
            .collect::<HashSet<_>>();
        match artist_ids.len() {
            0 => None,
            1 => db(store::get_artist(
                conn,
                artist_ids.into_iter().next().unwrap(),
            ))?
            .map(|artist| artist.name),
            _ => Some("Various Artists".to_string()),
        }
    };
    Ok(Album {
        id: a.id.clone(),
        title: if a.title.chars().any(char::is_alphanumeric) && a.title != "Unknown Album" {
            a.title.clone()
        } else {
            library_tracks
                .first()
                .and_then(|track| {
                    std::path::Path::new(&track.root_relative_path)
                        .parent()?
                        .file_name()
                })
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Untitled album".into())
        },
        artist_id: a.artist_id.clone(),
        artist_name,
        year: a.year.map(|y| y as u64),
        has_cover_art: a.has_cover_art != 0
            || db(crate::artwork::has_stored(conn, "album", &a.id))?,
        track_count: track_count.max(0) as u64,
    })
}

fn map_artist(
    conn: &mut diesel::SqliteConnection,
    library_id: &str,
    a: &models::Artist,
) -> Result<Artist, ServiceError> {
    let album_count = db(store::count_albums_for_artist(conn, library_id, &a.id))?;
    Ok(Artist {
        id: a.id.clone(),
        name: a.name.clone(),
        album_count: album_count.max(0) as u64,
    })
}

fn library_id(library: Option<Library>) -> &'static str {
    match library.unwrap_or(Library::Music) {
        Library::Music => "lib:music",
        Library::Audiobook => "lib:audiobook",
    }
}

fn page(offset: Option<u64>, limit: Option<u64>) -> (i64, i64) {
    (
        offset.unwrap_or(0) as i64,
        limit.unwrap_or(100).min(1000) as i64,
    )
}

const GUEST_PROGRESS_ACCOUNT_ID: &str = "__guest__";

fn progress_account_id(
    conn: &mut diesel::SqliteConnection,
    identity: &Identity,
    zero_account_guest_access: bool,
) -> Result<String, ServiceError> {
    match identity {
        Identity::User { account_id, .. } => Ok(account_id.clone()),
        Identity::Node { node_id } => Ok(format!("__satellite__:{node_id}")),
        Identity::Anonymous
            if zero_account_guest_access && db(store::count_accounts(conn))? == 0 =>
        {
            Ok(GUEST_PROGRESS_ACCOUNT_ID.to_string())
        }
        Identity::Anonymous => Err(err(401, "sign in to save audiobook progress")),
    }
}

// ================================================================== SessionService

impl SessionService for App {
    type Context = Ctx;

    fn authenticate(&self, _ctx: &Ctx, input: AuthRequest) -> Result<SessionInfo, ServiceError> {
        let mut conn = self.conn()?;

        // First-admin bootstrap: valid only while zero accounts exist (§7.4).
        if let Some(bt) = input.bootstrap_token.as_ref() {
            // The admin token authenticates the operator, so the guest-access policy does not
            // apply to it.
            if db(store::count_accounts(&mut conn))? == 0 {
                if self.config.admin_token.as_deref() != Some(bt.as_str()) {
                    return Err(err(403, "invalid bootstrap token"));
                }
                let acct = models::Account {
                    id: "admin@local".to_string(),
                    handle: "admin".to_string(),
                    display_name: None,
                    role: "admin".to_string(),
                    created_at: Utc::now().to_rfc3339(),
                };
                db(store::upsert_account(&mut conn, &acct))?;
                return self.mint_session(&mut conn, acct);
            }
        }

        if input.linkkeys_assertion.is_some() {
            return Err(err(
                400,
                "raw LinkKeys assertions are not accepted; use the browser login exchange",
            ));
        }

        if let Some(code) = input.linkkeys_exchange_code.as_deref() {
            if !self.config.linkkeys_local_rp && !self.config.linkkeys_rp {
                return Err(err(401, "LinkKeys login is disabled"));
            }
            let exchange = db(store::consume_linkkeys_exchange(
                &mut conn,
                &auth::sha256_hex(code),
            ))?
            .filter(|row| !crate::auth::local_rp::is_expired(&row.expires_at))
            .ok_or_else(|| err(401, "invalid or expired LinkKeys login exchange"))?;
            let acct = db(store::get_account(&mut conn, &exchange.account_id))?
                .ok_or_else(|| err(401, "LinkKeys account no longer exists"))?;
            return self.mint_session(&mut conn, acct);
        }

        Err(err(401, "no credential; login-less connections are guests"))
    }

    fn whoami(&self, ctx: &Ctx, _input: Page) -> Result<SessionInfo, ServiceError> {
        match &ctx.identity {
            Identity::User { account_id, .. } => {
                let mut conn = self.conn()?;
                let a = db(store::get_account(&mut conn, account_id))?
                    .ok_or_else(|| err(404, "account not found"))?;
                Ok(SessionInfo {
                    can_edit_library: Some(db(crate::artwork::can_edit(&mut conn, &a.id))?),
                    account_id: a.id,
                    handle: a.handle,
                    display_name: a.display_name,
                    role: to_role(&a.role),
                    can_admin: a.role == "admin",
                    token: None,
                })
            }
            Identity::Anonymous => {
                let mut conn = self.conn()?;
                if self.config.zero_account_guest_access
                    && db(store::count_accounts(&mut conn))? == 0
                {
                    Ok(SessionInfo {
                        account_id: GUEST_PROGRESS_ACCOUNT_ID.to_string(),
                        handle: "guest".to_string(),
                        display_name: None,
                        role: Role::Guest,
                        can_admin: true,
                        can_edit_library: Some(false),
                        token: None,
                    })
                } else {
                    Err(err(401, "not authenticated"))
                }
            }
            Identity::Node { node_id } => {
                let mut conn = self.conn()?;
                let satellite = db(store::satellite_by_id(&mut conn, node_id))?
                    .ok_or_else(|| err(401, "satellite credential is no longer valid"))?;
                Ok(SessionInfo {
                    account_id: format!("satellite:{}", satellite.id),
                    handle: satellite.name.clone(),
                    display_name: Some(satellite.name),
                    role: Role::Member,
                    can_admin: false,
                    can_edit_library: Some(false),
                    token: None,
                })
            }
        }
    }

    fn logout(&self, _ctx: &Ctx, _input: Page) -> Result<Ok, ServiceError> {
        // Token revocation happens at the transport (it holds the presented token). No-op here.
        Ok(Ok { ok: true })
    }

    fn delete_account(&self, ctx: &Ctx, input: DeleteAccountRequest) -> Result<Ok, ServiceError> {
        let account_id = match &ctx.identity {
            Identity::User { account_id, .. } => account_id,
            _ => return Err(err(401, "account authentication required")),
        };
        let mut conn = self.conn()?;
        let account = db(store::get_account(&mut conn, account_id))?
            .ok_or_else(|| err(404, "account not found"))?;
        if input.confirmation_handle != account.handle {
            return Err(err(400, "confirmation handle does not match"));
        }
        let music_root = self.config.music_dir.as_deref().unwrap_or(Path::new("."));
        crate::deletion::delete_account(&mut conn, music_root, account_id).map_err(|error| {
            match error {
                crate::deletion::DeletionError::AccountNotFound => err(404, error.to_string()),
                crate::deletion::DeletionError::LastAdmin => err(409, error.to_string()),
                _ => internal(error),
            }
        })?;
        Ok(Ok { ok: true })
    }
}

impl App {
    /// Read the track paths of a playlist file. An unreadable file has no entries.
    fn playlist_entries(&self, root_relative_path: &str) -> Vec<String> {
        self.config
            .music_dir
            .as_ref()
            .and_then(|root| std::fs::read_to_string(root.join(root_relative_path)).ok())
            .map(|text| libichoi::m3u::parse(&text))
            .unwrap_or_default()
    }

    fn mint_session(
        &self,
        conn: &mut diesel::SqliteConnection,
        acct: models::Account,
    ) -> Result<SessionInfo, ServiceError> {
        let minted = auth::mint_token();
        let lifetime = chrono::Duration::try_hours(self.config.session_lifetime_hours as i64)
            .ok_or_else(|| err(500, "invalid configured session lifetime"))?;
        let expires = Utc::now()
            .checked_add_signed(lifetime)
            .ok_or_else(|| err(500, "configured session lifetime is too large"))?
            .to_rfc3339();
        db(store::create_session(
            conn,
            &minted.sha256_hex,
            &acct.id,
            &expires,
        ))?;
        Ok(SessionInfo {
            can_edit_library: Some(db(crate::artwork::can_edit(conn, &acct.id))?),
            account_id: acct.id,
            handle: acct.handle,
            display_name: acct.display_name,
            role: to_role(&acct.role),
            can_admin: acct.role == "admin",
            token: Some(minted.token),
        })
    }
}

// ================================================================== LibraryService

impl LibraryService for App {
    type Context = Ctx;

    fn list_libraries(&self, _ctx: &Ctx, _input: Page) -> Result<LibrariesResponse, ServiceError> {
        let mut libraries = Vec::new();
        if self
            .config
            .music_dir
            .as_ref()
            .is_some_and(|path| path.is_dir())
        {
            libraries.push(LibraryInfo {
                kind: Library::Music,
            });
        }
        if self
            .config
            .audiobook_dir
            .as_ref()
            .is_some_and(|path| path.is_dir())
        {
            libraries.push(LibraryInfo {
                kind: Library::Audiobook,
            });
        }
        Ok(LibrariesResponse { libraries })
    }

    fn list_music_folders(&self, _ctx: &Ctx, _input: Page) -> Result<MusicFolders, ServiceError> {
        use crate::music_folders::{configured, COLLECTIONS, HEADINGS};
        let mut conn = self.conn()?;
        let mut folders = Vec::new();
        for (key, release_heading) in [(COLLECTIONS, false), (HEADINGS, true)] {
            for path in configured(&mut conn, key).map_err(internal)? {
                folders.push(MusicFolder {
                    path,
                    release_heading,
                });
            }
        }
        Ok(MusicFolders { folders })
    }

    fn get_music_folder(
        &self,
        _ctx: &Ctx,
        input: MusicFolder,
    ) -> Result<MusicFolderDetail, ServiceError> {
        use crate::music_folders as folders;
        let mut conn = self.conn()?;
        let key = if input.release_heading {
            folders::HEADINGS
        } else {
            folders::COLLECTIONS
        };
        if !folders::configured(&mut conn, key)
            .map_err(internal)?
            .contains(&input.path)
        {
            return Err(err(404, "music folder not found"));
        }
        let mut detail = MusicFolderDetail {
            albums: vec![],
            tracks: vec![],
        };
        if input.release_heading {
            for album in db(folders::releases(&mut conn, &input.path))? {
                detail
                    .albums
                    .push(map_album(&mut conn, "lib:music", &album)?);
            }
        } else {
            for (row, artist) in db(folders::tracks(&mut conn, &input.path))? {
                let mut track = map_track(&row);
                track.artist_name = artist;
                detail.tracks.push(track);
            }
        }
        Ok(detail)
    }

    fn list_albums(
        &self,
        _ctx: &Ctx,
        input: BrowseRequest,
    ) -> Result<AlbumsResponse, ServiceError> {
        let mut conn = self.conn()?;
        let (off, lim) = page(input.offset, input.limit);
        let library_id = library_id(input.library);
        let rows = db(store::list_albums(&mut conn, library_id, off, lim))?;
        let total = db(store::count_albums(&mut conn, library_id))?.max(0) as u64;
        let albums = rows
            .iter()
            .map(|a| map_album(&mut conn, library_id, a))
            .collect::<Result<Vec<_>, _>>()?;
        std::result::Result::Ok(AlbumsResponse { albums, total })
    }

    fn list_artists(
        &self,
        _ctx: &Ctx,
        input: BrowseRequest,
    ) -> Result<ArtistsResponse, ServiceError> {
        let mut conn = self.conn()?;
        let (off, lim) = page(input.offset, input.limit);
        let library_id = library_id(input.library);
        let rows = db(store::list_artists(&mut conn, library_id, off, lim))?;
        let total = db(store::count_artists(&mut conn, library_id))?.max(0) as u64;
        let artists = rows
            .iter()
            .map(|a| map_artist(&mut conn, library_id, a))
            .collect::<Result<Vec<_>, _>>()?;
        std::result::Result::Ok(ArtistsResponse { artists, total })
    }

    fn get_album(&self, _ctx: &Ctx, input: AlbumRequest) -> Result<AlbumDetail, ServiceError> {
        let mut conn = self.conn()?;
        let a = db(store::get_album(&mut conn, &input.album_id))?
            .ok_or_else(|| err(404, "album not found"))?;
        let track_rows = db(store::credited_tracks_for_album(&mut conn, &input.album_id))?;
        let library_id = track_rows
            .first()
            .map(|(track, _)| track.library_id.as_str())
            .unwrap_or("lib:music");
        let album = map_album(&mut conn, library_id, &a)?;
        let tracks = track_rows
            .into_iter()
            .map(|(row, artist)| {
                let mut track = map_track(&row);
                track.artist_name = artist;
                track.album_title = Some(album.title.clone());
                track
            })
            .collect();
        std::result::Result::Ok(AlbumDetail { album, tracks })
    }

    fn get_artist(&self, _ctx: &Ctx, input: ArtistRequest) -> Result<ArtistDetail, ServiceError> {
        let mut conn = self.conn()?;
        let a = db(store::get_artist(&mut conn, &input.artist_id))?
            .ok_or_else(|| err(404, "artist not found"))?;
        let library_id = library_id(input.library);
        let artist = map_artist(&mut conn, library_id, &a)?;
        let album_rows = db(store::albums_for_artist(
            &mut conn,
            library_id,
            &input.artist_id,
        ))?;
        let albums = album_rows
            .iter()
            .map(|al| map_album(&mut conn, library_id, al))
            .collect::<Result<Vec<_>, _>>()?;
        std::result::Result::Ok(ArtistDetail { artist, albums })
    }

    fn search(&self, _ctx: &Ctx, input: SearchRequest) -> Result<SearchResponse, ServiceError> {
        let mut conn = self.conn()?;
        let lim = input.limit.unwrap_or(50).min(500) as i64;
        let library_id = library_id(input.library);
        let artist_rows = db(store::search_artists(
            &mut conn,
            library_id,
            &input.query,
            lim,
        ))?;
        let album_rows = db(store::search_albums(
            &mut conn,
            library_id,
            &input.query,
            lim,
        ))?;
        let track_rows = db(store::search_tracks(
            &mut conn,
            library_id,
            &input.query,
            lim,
        ))?;
        let tracks = track_rows
            .iter()
            .map(|track| map_search_track(&mut conn, track))
            .collect::<Result<Vec<_>, _>>()?;
        let artists = artist_rows
            .iter()
            .map(|a| map_artist(&mut conn, library_id, a))
            .collect::<Result<Vec<_>, _>>()?;
        let albums = album_rows
            .iter()
            .map(|a| map_album(&mut conn, library_id, a))
            .collect::<Result<Vec<_>, _>>()?;
        std::result::Result::Ok(SearchResponse {
            artists,
            albums,
            tracks,
        })
    }

    fn export_manifest(
        &self,
        ctx: &Ctx,
        input: ExportManifestRequest,
    ) -> Result<ExportManifest, ServiceError> {
        let mut conn = self.conn()?;
        require_export_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        crate::federation::export_manifest(&mut conn, &input.track_id)
    }

    fn export_chunk(
        &self,
        ctx: &Ctx,
        input: ExportChunkRequest,
    ) -> Result<ExportChunk, ServiceError> {
        let mut conn = self.conn()?;
        require_export_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        crate::federation::export_chunk(&mut conn, &input)
    }

    fn list_playlists(
        &self,
        ctx: &Ctx,
        input: BrowseRequest,
    ) -> Result<PlaylistsResponse, ServiceError> {
        let mut conn = self.conn()?;
        let viewer = match &ctx.identity {
            Identity::User { account_id, .. } => Some(account_id.as_str()),
            _ => None,
        };
        let blocked_owners = match viewer {
            Some(account_id) => db(store::blocked_account_ids(&mut conn, account_id))?
                .into_iter()
                .collect::<HashSet<_>>(),
            None => HashSet::new(),
        };
        let (offset, limit) = page(input.offset, input.limit);
        let visible: Vec<_> = db(store::list_playlists(&mut conn))?
            .into_iter()
            .filter(|playlist| {
                if playlist.visibility == "private" {
                    // A private playlist is visible only to its owner.
                    playlist.owner.is_some() && playlist.owner.as_deref() == viewer
                } else {
                    playlist
                        .owner
                        .as_ref()
                        .is_none_or(|owner| !blocked_owners.contains(owner))
                }
            })
            .collect();
        let total = visible.len() as u64;
        let mut playlists = Vec::new();
        for p in visible
            .into_iter()
            .skip(offset.max(0) as usize)
            .take(limit.max(0) as usize)
        {
            // Count what get_playlist returns: a repeated entry counts, a missing file does not.
            let entries = self.playlist_entries(&p.root_relative_path);
            let known = db(store::known_music_paths(&mut conn, &entries))?;
            let entry_count = entries.iter().filter(|path| known.contains(*path)).count() as u64;
            playlists.push(Playlist {
                id: p.id,
                name: p.name,
                owner: p.owner,
                entry_count,
                root_relative_path: p.root_relative_path,
            });
        }
        std::result::Result::Ok(PlaylistsResponse { playlists, total })
    }

    fn get_playlist(
        &self,
        ctx: &Ctx,
        input: PlaylistRequest,
    ) -> Result<PlaylistDetail, ServiceError> {
        let mut conn = self.conn()?;
        let p = db(store::get_playlist(&mut conn, &input.playlist_id))?
            .ok_or_else(|| err(404, "playlist not found"))?;
        let viewer = match &ctx.identity {
            Identity::User { account_id, .. } => Some(account_id.as_str()),
            _ => None,
        };
        let hidden = if p.visibility == "private" {
            // A private playlist is visible only to its owner.
            p.owner.is_none() || p.owner.as_deref() != viewer
        } else {
            match (viewer, p.owner.as_deref()) {
                (Some(account_id), Some(owner)) => {
                    db(store::account_is_blocked(&mut conn, account_id, owner))?
                }
                _ => false,
            }
        };
        if hidden {
            return Err(err(404, "playlist not found"));
        }
        let mut tracks = Vec::new();
        for path in self.playlist_entries(&p.root_relative_path) {
            if let Some(track) = db(store::track_by_library_root_path(
                &mut conn,
                "lib:music",
                &path,
            ))? {
                tracks.push(map_search_track(&mut conn, &track)?);
            }
        }
        std::result::Result::Ok(PlaylistDetail {
            playlist: Playlist {
                id: p.id,
                name: p.name,
                owner: p.owner,
                entry_count: tracks.len() as u64,
                root_relative_path: p.root_relative_path,
            },
            tracks,
        })
    }

    fn delete_playlist(&self, ctx: &Ctx, input: DeletePlaylistRequest) -> Result<Ok, ServiceError> {
        let (account_id, is_admin) = match &ctx.identity {
            Identity::User { account_id, role } => (account_id, role == "admin"),
            Identity::Anonymous => return Err(err(401, "authentication required")),
            Identity::Node { .. } => return Err(err(403, "account authentication required")),
        };
        let mut conn = self.conn()?;
        let playlist = db(store::get_playlist(&mut conn, &input.playlist_id))?
            .ok_or_else(|| err(404, "playlist not found"))?;
        if !is_admin && playlist.owner.as_deref() != Some(account_id.as_str()) {
            return Err(err(403, "playlist owner or admin role required"));
        }
        let music_root = self.config.music_dir.as_deref().unwrap_or(Path::new("."));
        crate::deletion::delete_playlist(&mut conn, music_root, &input.playlist_id).map_err(
            |error| match error {
                crate::deletion::DeletionError::PlaylistNotFound => err(404, error.to_string()),
                _ => internal(error),
            },
        )?;
        Ok(Ok { ok: true })
    }

    fn block_account(&self, ctx: &Ctx, input: BlockAccountRequest) -> Result<Ok, ServiceError> {
        let blocker_account_id = match &ctx.identity {
            Identity::User { account_id, .. } => account_id,
            _ => return Err(err(401, "sign in to block an account")),
        };
        if blocker_account_id == &input.account_id {
            return Err(err(400, "an account cannot block itself"));
        }
        let mut conn = self.conn()?;
        if db(store::get_account(&mut conn, &input.account_id))?.is_none() {
            return Err(err(404, "account not found"));
        }
        db(store::block_account(
            &mut conn,
            &models::AccountBlock {
                blocker_account_id: blocker_account_id.clone(),
                blocked_account_id: input.account_id.clone(),
                created_at: Utc::now().to_rfc3339(),
            },
        ))?;
        db(store::remove_account_from_owned_shares(
            &mut conn,
            blocker_account_id,
            &input.account_id,
        ))?;
        Ok(Ok { ok: true })
    }

    fn unblock_account(&self, ctx: &Ctx, input: BlockAccountRequest) -> Result<Ok, ServiceError> {
        let blocker_account_id = match &ctx.identity {
            Identity::User { account_id, .. } => account_id,
            _ => return Err(err(401, "sign in to unblock an account")),
        };
        let mut conn = self.conn()?;
        db(store::unblock_account(
            &mut conn,
            blocker_account_id,
            &input.account_id,
        ))?;
        Ok(Ok { ok: true })
    }

    fn list_blocked_accounts(
        &self,
        ctx: &Ctx,
        input: Page,
    ) -> Result<BlockedAccountsResponse, ServiceError> {
        let blocker_account_id = match &ctx.identity {
            Identity::User { account_id, .. } => account_id,
            _ => return Err(err(401, "sign in to list blocked accounts")),
        };
        let mut conn = self.conn()?;
        let (offset, limit) = page(input.offset, input.limit);
        let blocks = db(store::list_account_blocks(
            &mut conn,
            blocker_account_id,
            offset,
            limit,
        ))?;
        let accounts = blocks
            .into_iter()
            .map(|(block, account)| BlockedAccount {
                account_id: account.id,
                handle: account.handle,
                display_name: account.display_name,
                blocked_at: parse_dt(&block.created_at),
            })
            .collect();
        let total = db(store::count_account_blocks(&mut conn, blocker_account_id))?;
        Ok(BlockedAccountsResponse {
            accounts,
            total: total.max(0) as u64,
        })
    }

    fn get_cover_art(&self, ctx: &Ctx, input: CoverArtRequest) -> Result<CoverArt, ServiceError> {
        self.get_artwork(
            ctx,
            ArtworkRequest {
                kind: ArtworkKind::Album,
                id: input.album_id,
                max_size: input.max_size,
            },
        )
    }

    fn get_artwork(&self, _ctx: &Ctx, input: ArtworkRequest) -> Result<CoverArt, ServiceError> {
        let app = self.clone();
        self.artwork_worker.run(move || {
            let mut conn = app.conn()?;
            if !db(crate::artwork::exists(&mut conn, &input.kind, &input.id))? {
                return Err(err(404, "album or artist not found"));
            }
            crate::artwork::resolve(
                &mut conn,
                &input.kind,
                &input.id,
                input.max_size.unwrap_or(512),
            )
            .map_err(|error| err(500, format!("could not load artwork: {error}")))?
            .ok_or_else(|| err(404, "no cover art"))
        })
    }

    fn list_artwork_candidates(
        &self,
        _ctx: &Ctx,
        input: ArtworkCandidatesRequest,
    ) -> Result<ArtworkCandidates, ServiceError> {
        let app = self.clone();
        self.artwork_worker.run(move || {
            let mut conn = app.conn()?;
            if !db(crate::artwork::exists(&mut conn, &input.kind, &input.id))? {
                return Err(err(404, "album or artist not found"));
            }
            let candidates = crate::artwork_discovery::list(&mut conn, &input.kind, &input.id)
                .map_err(internal)?;
            let total = candidates.len() as u64;
            let (offset, limit) = page(input.offset, input.limit);
            Ok(ArtworkCandidates {
                total,
                candidates: candidates
                    .into_iter()
                    .skip(offset as usize)
                    .take(limit.min(100) as usize)
                    .map(|(candidate, suggested)| ArtworkCandidate {
                        id: candidate.id,
                        label: candidate.label,
                        width: candidate.width.into(),
                        height: candidate.height.into(),
                        role: candidate.role,
                        suggested,
                    })
                    .collect(),
            })
        })
    }

    fn get_artwork_candidate(
        &self,
        _ctx: &Ctx,
        input: ArtworkCandidateRequest,
    ) -> Result<CoverArt, ServiceError> {
        let app = self.clone();
        self.artwork_worker.run(move || {
            let mut conn = app.conn()?;
            crate::artwork_discovery::candidate(
                &mut conn,
                &input.kind,
                &input.id,
                &input.candidate_id,
                input.max_size.unwrap_or(256),
            )
            .map_err(internal)?
            .ok_or_else(|| {
                err(
                    404,
                    "This image changed or is no longer available. Rescan the library.",
                )
            })
        })
    }

    fn set_artwork(&self, ctx: &Ctx, input: SetArtworkRequest) -> Result<Ok, ServiceError> {
        let account = match &ctx.identity {
            Identity::User { account_id, .. } => account_id,
            Identity::Anonymous => return Err(err(401, "sign in to choose cover art")),
            _ => return Err(err(403, "a member account is required to choose cover art")),
        };
        let mut conn = self.conn()?;
        if !db(crate::artwork::exists(&mut conn, &input.kind, &input.id))? {
            return Err(err(404, "album or artist not found"));
        }
        if !db(crate::artwork::can_edit(&mut conn, account))? {
            return Err(err(403, "Edit library artwork permission is required."));
        }
        let kind = crate::artwork::kind_name(&input.kind);
        if input.data.is_some() && input.candidate_id.is_some() {
            return Err(err(400, "Choose an image or upload a file, not both."));
        }
        if let Some(candidate_id) = input.candidate_id {
            let art = crate::artwork_discovery::candidate(
                &mut conn,
                &input.kind,
                &input.id,
                &candidate_id,
                1600,
            )
            .map_err(internal)?
            .ok_or_else(|| {
                err(
                    404,
                    "This image changed or is no longer available. Rescan the library.",
                )
            })?;
            db(crate::artwork::save(
                &mut conn,
                kind,
                &input.id,
                "manual",
                &art,
                Some(account),
            ))?;
            return Ok(Ok { ok: true });
        }
        match input.data {
            Some(bytes) => {
                let art = crate::artwork::normalize(&bytes, 1600)
                    .map_err(|_| err(400, "Choose a valid JPEG, PNG, GIF, or WebP image, up to 8 MB and 8192 pixels per side."))?;
                db(crate::artwork::save(
                    &mut conn,
                    kind,
                    &input.id,
                    "manual",
                    &art,
                    Some(account),
                ))?;
            }
            None => db(crate::artwork::reset(&mut conn, kind, &input.id))?,
        }
        Ok(Ok { ok: true })
    }

    fn get_audiobook_progress(
        &self,
        ctx: &Ctx,
        input: AudiobookProgressRequest,
    ) -> Result<AudiobookProgressResponse, ServiceError> {
        let mut conn = self.conn()?;
        let account_id = progress_account_id(
            &mut conn,
            &ctx.identity,
            self.config.zero_account_guest_access,
        )?;
        let rows = db(store::audiobook_progress_for_tracks(
            &mut conn,
            &account_id,
            &input.track_ids,
        ))?;
        Ok(AudiobookProgressResponse {
            progress: rows
                .into_iter()
                .map(|row| AudiobookProgress {
                    track_id: row.track_id,
                    position_ms: row.position_ms.max(0) as u64,
                    completed: row.completed != 0,
                    updated_at: parse_dt(&row.updated_at),
                })
                .collect(),
        })
    }

    fn update_audiobook_progress(
        &self,
        ctx: &Ctx,
        input: UpdateAudiobookProgressRequest,
    ) -> Result<AudiobookProgress, ServiceError> {
        let mut conn = self.conn()?;
        let account_id = progress_account_id(
            &mut conn,
            &ctx.identity,
            self.config.zero_account_guest_access,
        )?;
        let track = db(store::get_track(&mut conn, &input.track_id))?
            .ok_or_else(|| err(404, "track not found"))?;
        if track.library_id != "lib:audiobook" {
            return Err(err(400, "progress can only be saved for audiobook tracks"));
        }
        let now = Utc::now();
        let position_ms = if input.completed {
            track.duration_ms.max(0) as u64
        } else {
            input.position_ms.min(track.duration_ms.max(0) as u64)
        };
        let row = models::AudiobookProgress {
            account_id,
            track_id: input.track_id.clone(),
            position_ms: position_ms as i64,
            completed: i32::from(input.completed),
            updated_at: now.to_rfc3339(),
        };
        db(store::upsert_audiobook_progress(&mut conn, &row))?;
        Ok(AudiobookProgress {
            track_id: input.track_id,
            position_ms,
            completed: input.completed,
            updated_at: now,
        })
    }

    fn report_content(
        &self,
        ctx: &Ctx,
        input: ReportContentRequest,
    ) -> Result<ContentReport, ServiceError> {
        let reporter_account_id = match &ctx.identity {
            Identity::User { account_id, .. } => account_id.clone(),
            _ => return Err(err(401, "sign in to report content")),
        };
        if input
            .details
            .as_ref()
            .is_some_and(|details| details.chars().count() > 2_000)
        {
            return Err(err(400, "report details must not exceed 2,000 characters"));
        }
        let mut conn = self.conn()?;
        let target_exists = match &input.target_type {
            ContentReportTargetType::Playlist => {
                db(store::get_playlist(&mut conn, &input.target_id))?.is_some()
            }
            ContentReportTargetType::Account => {
                db(store::get_account(&mut conn, &input.target_id))?.is_some()
            }
        };
        if !target_exists {
            return Err(err(404, "report target not found"));
        }
        let now = Utc::now();
        let row = models::ContentReport {
            id: uuid::Uuid::new_v4().to_string(),
            reporter_account_id,
            target_type: content_report_target_type_str(&input.target_type).to_string(),
            target_id: input.target_id,
            reason: content_report_reason_str(&input.reason).to_string(),
            details: input.details,
            status: "open".to_string(),
            created_at: now.to_rfc3339(),
            resolved_at: None,
        };
        db(store::insert_content_report(&mut conn, &row))?;
        Ok(map_content_report(row))
    }
}

// ================================================================== PlayerService

fn default_player_state(player_id: &str) -> models::PlayerStateRow {
    models::PlayerStateRow {
        player_id: player_id.to_string(),
        status: "stopped".to_string(),
        current_index: None,
        position_ms: None,
        volume: 100,
        repeat_mode: "off".to_string(),
        shuffle: 0,
        revision: 0,
        playback_id: None,
        current_queue_item_id: None,
        error: None,
        listener_account_id: None,
    }
}

impl App {
    pub fn load_player_state(
        &self,
        conn: &mut diesel::SqliteConnection,
        player_id: &str,
    ) -> Result<PlayerState, ServiceError> {
        let st = db(store::get_state(conn, player_id))?;
        let items = db(store::queue_items(conn, player_id))?;
        let queue = items
            .iter()
            .map(|it| {
                let t = store::get_track(conn, &it.track_id).ok().flatten();
                QueueItem {
                    queue_item_id: it.id.max(0) as u64,
                    track_id: it.track_id.clone(),
                    library: t.as_ref().map(|track| {
                        if track.library_id == "lib:audiobook" {
                            Library::Audiobook
                        } else {
                            Library::Music
                        }
                    }),
                    title: t.as_ref().map(|t| t.title.clone()),
                    artist: None,
                    duration_ms: t.as_ref().map(|t| t.duration_ms.max(0) as u64),
                }
            })
            .collect();
        let st = st.unwrap_or_else(|| default_player_state(player_id));
        let can_undo = db(store::player_undo_state(conn, player_id))?.is_some();
        std::result::Result::Ok(PlayerState {
            player_id: player_id.to_string(),
            revision: st.revision.max(0) as u64,
            status: to_status(&st.status),
            current_index: st.current_index.map(|n| n as u64),
            playback_id: st.playback_id,
            position_ms: st.position_ms.map(|n| n.max(0) as u64),
            volume: st.volume.clamp(0, 100) as u64,
            repeat_mode: to_repeat_mode(&st.repeat_mode),
            shuffle: st.shuffle != 0,
            error: st.error,
            can_undo,
            queue,
        })
    }

    pub fn can_access_player(&self, identity: &Identity, player_id: &str) -> bool {
        let Ok(mut conn) = self.pool.get() else {
            return false;
        };
        let Ok(Some(player)) = store::get_player(&mut conn, player_id) else {
            return false;
        };
        let Some(device_id) = player.output_device_id.as_deref() else {
            return match player.owner_account_id.as_deref() {
                Some(owner) => {
                    owned_share_allows(&mut conn, player_id, owner, identity).unwrap_or(false)
                }
                None => !matches!(identity, Identity::Node { .. }),
            };
        };
        if let Identity::Node { node_id } = identity {
            return store::device_by_id(&mut conn, device_id)
                .ok()
                .flatten()
                .is_some_and(|device| {
                    device.enabled != 0 && device.node_id == format!("sat:{node_id}")
                });
        }
        let account_id = match identity {
            Identity::User { account_id, .. } => Some(account_id.as_str()),
            _ => None,
        };
        store::device_visible_to(&mut conn, device_id, account_id).unwrap_or(false)
    }

    pub fn record_node_report(&self, report: NodeReport) -> Result<PlayerState, ServiceError> {
        let mut conn = self.conn()?;
        // Every report carries the node's current ability to make sound, so this tracks the
        // live value rather than only the moment it changes.
        let health_changed = self
            .output_health
            .set_blocked(&report.player_id, report.audio_blocked.unwrap_or(false));
        let event = report.event.as_ref().unwrap_or(&NodeEvent::State);
        log::info!(
            "node report received: player={} event={} status={} queue_item={:?} playback={:?} position_ms={:?} audio_blocked={}",
            report.player_id,
            node_event_str(event),
            status_str(&report.status),
            report.queue_item_id,
            report.playback_id,
            report.position_ms,
            report.audio_blocked.unwrap_or(false)
        );
        let (state, directive, progress_changed) = match event {
            NodeEvent::Ready => (
                self.load_player_state(&mut conn, &report.player_id)?,
                None,
                false,
            ),
            NodeEvent::Completed => {
                let (Some(playback_id), Some(queue_item_id)) =
                    (report.playback_id.as_deref(), report.queue_item_id)
                else {
                    return Err(err(
                        400,
                        "completed report requires playback and queue item ids",
                    ));
                };
                let command = PlayerCommand::Variant17(CmdPlaybackCompleted {
                    op: "playback-completed".to_string(),
                    playback_id: playback_id.to_string(),
                    queue_item_id,
                });
                let previous_revision = self
                    .load_player_state(&mut conn, &report.player_id)?
                    .revision;
                let result = crate::db::write_transaction(&mut conn, |conn| {
                    apply_player_command(self, conn, &report.player_id, &command, None)
                        .map_err(PlayerTxnError::Service)
                })
                .map_err(player_txn_error)?;
                let progress_changed = result.0.revision != previous_revision;
                (result.0, result.1, progress_changed)
            }
            NodeEvent::Failed => {
                let (Some(playback_id), Some(queue_item_id)) =
                    (report.playback_id.as_deref(), report.queue_item_id)
                else {
                    return Err(err(
                        400,
                        "failed report requires playback and queue item ids",
                    ));
                };
                let command = PlayerCommand::Variant18(CmdPlaybackFailed {
                    op: "playback-failed".to_string(),
                    playback_id: playback_id.to_string(),
                    queue_item_id,
                    error: report
                        .error
                        .clone()
                        .unwrap_or_else(|| "output playback failed".to_string()),
                });
                let result = crate::db::write_transaction(&mut conn, |conn| {
                    apply_player_command(self, conn, &report.player_id, &command, None)
                        .map_err(PlayerTxnError::Service)
                })
                .map_err(player_txn_error)?;
                (result.0, result.1, false)
            }
            NodeEvent::State => {
                let (state, progress_changed) =
                    crate::db::write_transaction(&mut conn, |conn| -> Result<_, PlayerTxnError> {
                        let mut row = db(store::get_state(conn, &report.player_id))?
                            .unwrap_or_else(|| default_player_state(&report.player_id));
                        let queue = db(store::queue_items(conn, &report.player_id))?;
                        normalize_current_item(&mut row, &queue);
                        let identifies_playback =
                            report.playback_id.is_some() || report.queue_item_id.is_some();
                        if !identifies_playback
                            || !matches!(
                                (report.playback_id.as_deref(), report.queue_item_id),
                                (Some(playback_id), Some(queue_item_id))
                                    if matches_playback(&row, playback_id, queue_item_id)
                            )
                        {
                            return self
                                .load_player_state(conn, &report.player_id)
                                .map(|state| (state, false))
                                .map_err(PlayerTxnError::Service);
                        }
                        row.status = status_str(&report.status).to_string();
                        if let Some(position) = report.position_ms {
                            row.position_ms = Some(position.min(i64::MAX as u64) as i64);
                        }
                        if matches!(report.status, PlayerStatus::Stopped) {
                            row.playback_id = None;
                        }
                        if matches!(report.status, PlayerStatus::Playing) {
                            row.error = None;
                        }
                        row.revision = row.revision.saturating_add(1);
                        let progress_changed = record_player_progress(conn, &row, &queue, false)?;
                        db(store::upsert_state(conn, &row))?;
                        Ok((
                            self.load_player_state(conn, &report.player_id)
                                .map_err(PlayerTxnError::Service)?,
                            progress_changed,
                        ))
                    })
                    .map_err(player_txn_error)?;
                (state, None, progress_changed)
            }
        };
        self.publish_player_transition(&report.player_id, &state, directive);
        if health_changed {
            self.changes.publish(ChangeTopic::Players);
        }
        if progress_changed {
            self.changes.publish(ChangeTopic::Progress);
        }
        Ok(state)
    }

    fn publish_player_transition(
        &self,
        player_id: &str,
        state: &PlayerState,
        directive: Option<NodeDirective>,
    ) {
        let directive_name = directive.as_ref().map(node_directive_str).unwrap_or("none");
        log::info!(
            "player state committed: player={player_id} revision={} status={} current_index={:?} queue_items={} position_ms={:?} volume={} repeat={} shuffle={} directive={directive_name}",
            state.revision,
            status_str(&state.status),
            state.current_index,
            state.queue.len(),
            state.position_ms,
            state.volume,
            repeat_mode_str(&state.repeat_mode),
            state.shuffle
        );
        if let Some(directive) = directive {
            self.nodes.publish(
                player_id,
                libichoi::csil_channel::encode_node_directive(&directive),
            );
        }
        self.subs
            .publish(player_id, &crate::transport::player_state_frame(state));
    }

    /// Send the persisted desired state when an output session connects. Live packets are
    /// reliable and ordered. This reconciliation is only needed for a new connection.
    pub fn reconcile_player_output(&self, player_id: &str) -> Result<(), ServiceError> {
        let mut conn = self.conn()?;
        let state = db(store::get_state(&mut conn, player_id))?
            .unwrap_or_else(|| default_player_state(player_id));
        let queue = db(store::queue_items(&mut conn, player_id))?;
        log::info!(
            "reconciling output from persisted state: player={player_id} status={} queue_items={} current_index={:?} position_ms={:?} volume={}",
            state.status,
            queue.len(),
            state.current_index,
            state.position_ms,
            state.volume
        );
        self.nodes.publish(
            player_id,
            libichoi::csil_channel::encode_node_directive(&NodeDirective::Variant4(DirVolume {
                op: "volume".to_string(),
                player_id: player_id.to_string(),
                volume: state.volume.clamp(0, 100) as u64,
            })),
        );
        if state.status == "playing" {
            if let Some(load) = load_directive(player_id, &state, &queue) {
                self.nodes.publish(
                    player_id,
                    libichoi::csil_channel::encode_node_directive(&load),
                );
            }
        }
        Ok(())
    }
}

impl PlayerService for App {
    type Context = Ctx;

    fn list_players(
        &self,
        ctx: &Ctx,
        input: ListPlayersRequest,
    ) -> Result<ListPlayersResponse, ServiceError> {
        let mut conn = self.conn()?;
        let kind = input.kind.as_ref().map(|k| match k {
            PlayerKind::Shared => "shared",
            PlayerKind::Private => "private",
        });
        let server_output_enabled = setting_enabled(&mut conn, "server_output_enabled")?;
        let mut players: Vec<Player> = db(store::list_players(&mut conn, kind))?
            .into_iter()
            // Reconcile against live connections: a shared device is only listed while a
            // connection is actually acting as its output (§6). Private players are unaffected.
            .filter(|p| {
                if let Identity::Node { node_id } = &ctx.identity {
                    let Some(device_id) = p.output_device_id.as_deref() else {
                        return false;
                    };
                    return store::device_by_id(&mut conn, device_id)
                        .ok()
                        .flatten()
                        .is_some_and(|device| {
                            device.enabled != 0 && device.node_id == format!("sat:{node_id}")
                        });
                }
                if p.kind != "shared" {
                    return true;
                }
                if p.id.starts_with("player:core:") && !server_output_enabled {
                    return false;
                }
                if let Some(device_id) = p.output_device_id.as_deref() {
                    let account_id = match &ctx.identity {
                        Identity::User { account_id, .. } => Some(account_id.as_str()),
                        _ => None,
                    };
                    let live = p.id.starts_with("player:core:") || self.nodes.is_present(&p.id);
                    return live
                        && store::device_visible_to(&mut conn, device_id, account_id)
                            .unwrap_or(false);
                }
                self.presence.is_present(&p.id)
                    && p.owner_account_id.as_deref().is_none_or(|owner| {
                        owned_share_allows(&mut conn, &p.id, owner, &ctx.identity).unwrap_or(false)
                    })
            })
            .map(|p| Player {
                audio_blocked: self.output_health.is_blocked(&p.id).then_some(true),
                id: p.id,
                kind: if p.kind == "private" {
                    PlayerKind::Private
                } else {
                    PlayerKind::Shared
                },
                name: p.name,
                node_id: None,
                device_id: p.output_device_id,
                owner: p.owner_account_id,
            })
            .collect();
        players.sort_by(|a, b| a.name.cmp(&b.name));
        std::result::Result::Ok(ListPlayersResponse { players })
    }

    fn get_state(&self, ctx: &Ctx, input: SubscribeRequest) -> Result<PlayerState, ServiceError> {
        let mut conn = self.conn()?;
        if db(store::get_player(&mut conn, &input.player_id))?.is_none() {
            return Err(err(404, "player not found"));
        }
        drop(conn);
        if !self.can_access_player(&ctx.identity, &input.player_id) {
            return Err(err(403, "this player is not available to this account"));
        }
        let mut conn = self.conn()?;
        self.load_player_state(&mut conn, &input.player_id)
    }

    fn subscribe(&self, _ctx: &Ctx, _msg: SubscribeRequest) -> Result<(), ServiceError> {
        // The transport registers the subscriber and sends the initial state after attach.
        std::result::Result::Ok(())
    }

    fn control(&self, ctx: &Ctx, input: CommandRequest) -> Result<PlayerState, ServiceError> {
        let mut conn = self.conn()?;
        let pid = &input.player_id;
        let command_name = player_command_str(&input.command);
        log::info!(
            "player command received: player={pid} command={command_name} actor={}",
            transfer_owner(ctx)
        );
        if let Some(player) = db(store::get_player(&mut conn, pid))? {
            let anonymous_guest_share = self.config.anonymous_jukebox
                && matches!(ctx.identity, Identity::Anonymous)
                && player.kind == "shared"
                && player.output_device_id.is_none()
                && player.owner_account_id.is_none();
            let output_report = matches!(
                &input.command,
                PlayerCommand::Variant17(_)
                    | PlayerCommand::Variant18(_)
                    | PlayerCommand::Variant19(_)
            );
            if output_report {
                let browser_output_owns_player = player.kind == "shared"
                    && player.output_device_id.is_none()
                    && match (&ctx.identity, player.owner_account_id.as_deref()) {
                        (Identity::User { account_id, .. }, Some(owner)) => account_id == owner,
                        (Identity::Anonymous, None) => {
                            anonymous_guest_share
                                || (self.config.zero_account_guest_access
                                    && db(store::count_accounts(&mut conn))? == 0)
                        }
                        _ => false,
                    };
                if !browser_output_owns_player {
                    return Err(err(
                        403,
                        "only the browser output owner may report playback events",
                    ));
                }
            }
            let mut node_owns_device = false;
            if let Some(device_id) = player.output_device_id.as_deref() {
                let owns_device = match &ctx.identity {
                    Identity::Node { node_id } => db(store::device_by_id(&mut conn, device_id))?
                        .is_some_and(|device| {
                            device.enabled != 0 && device.node_id == format!("sat:{node_id}")
                        }),
                    _ => false,
                };
                node_owns_device = owns_device;
                if matches!(&ctx.identity, Identity::Node { .. }) && !owns_device {
                    return Err(err(403, "satellites may only control their own outputs"));
                }
                let account_id = match &ctx.identity {
                    Identity::User { account_id, .. } => Some(account_id.as_str()),
                    _ => None,
                };
                if !owns_device && !db(store::device_visible_to(&mut conn, device_id, account_id))?
                {
                    return Err(err(403, "this output is not available to your group"));
                }
            } else if matches!(ctx.identity, Identity::Node { .. }) {
                return Err(err(403, "satellites may only control their own outputs"));
            }
            // Before the first account, guests control shared devices only when the operator
            // allows elevated zero-account guest access.
            if player.kind == "shared"
                && !anonymous_guest_share
                && (!self.config.zero_account_guest_access
                    || db(store::count_accounts(&mut conn))? > 0)
            {
                match &ctx.identity {
                    Identity::User { .. } => {}
                    Identity::Node { .. } if node_owns_device => {}
                    _ => return Err(err(401, "must be signed in to control shared devices")),
                }
            }
            if let (None, Some(owner)) = (
                player.output_device_id.as_deref(),
                player.owner_account_id.as_deref(),
            ) {
                if !owned_share_allows(&mut conn, pid, owner, &ctx.identity)? {
                    return Err(err(403, "this device is not shared with your account"));
                }
            }
        } else {
            return Err(err(404, "player not found"));
        }
        // Outer `None` keeps the stored listener (satellite commands). An anonymous command
        // replaces it, so guest playback is never attributed to an earlier signed-in listener.
        // Guest progress is recorded only on a zero-account instance that permits it.
        let listener_account_id: Option<Option<String>> = match &ctx.identity {
            Identity::User { account_id, .. } => Some(Some(account_id.clone())),
            Identity::Anonymous => Some(
                (self.config.zero_account_guest_access
                    && db(store::count_accounts(&mut conn))? == 0)
                    .then(|| GUEST_PROGRESS_ACCOUNT_ID.to_string()),
            ),
            Identity::Node { .. } => None,
        };
        let previous_revision =
            db(store::get_state(&mut conn, pid))?.map_or(0, |state| state.revision.max(0) as u64);
        let result = crate::db::write_transaction(&mut conn, |conn| {
            apply_player_command(
                self,
                conn,
                pid,
                &input.command,
                listener_account_id.as_ref().map(Option::as_deref),
            )
            .map_err(PlayerTxnError::Service)
        })
        .map_err(player_txn_error);
        let (state, directive) = match result {
            Ok(result) => result,
            Err(error) => {
                log::info!(
                    "player command rejected: player={pid} command={command_name} code={} error={}",
                    error.code,
                    error.message
                );
                return Err(error);
            }
        };
        self.publish_player_transition(pid, &state, directive);
        if state.revision != previous_revision
            && matches!(
                input.command,
                PlayerCommand::Variant17(_) | PlayerCommand::Variant19(_)
            )
        {
            self.changes.publish(ChangeTopic::Progress);
        }
        Ok(state)
    }

    fn enable_share(
        &self,
        ctx: &Ctx,
        input: EnableShareRequest,
    ) -> Result<ShareResult, ServiceError> {
        let mut conn = self.conn()?;
        // Signed-in users share under their handle. Anonymous users can share when no account
        // exists or when the operator enables the anonymous jukebox policy.
        let (handle, owner, id_seed) = match &ctx.identity {
            Identity::User { account_id, .. } => {
                let acct = db(store::get_account(&mut conn, account_id))?
                    .ok_or_else(|| err(404, "account not found"))?;
                (acct.handle, Some(acct.id.clone()), acct.id)
            }
            Identity::Node { .. } => {
                return Err(err(403, "satellites cannot create additional outputs"));
            }
            _ => {
                if self.config.anonymous_jukebox
                    || (self.config.zero_account_guest_access
                        && db(store::count_accounts(&mut conn))? == 0)
                {
                    ("Guest".to_string(), None, "guest".to_string())
                } else {
                    return Err(err(401, "must be signed in to share a device"));
                }
            }
        };
        let suffix = input
            .suffix
            .unwrap_or_else(|| libichoi::share::DEFAULT_SUFFIX.to_string());
        libichoi::share::validate_suffix(&suffix).map_err(|e| err(409, e.to_string()))?;
        let name = libichoi::share::share_name(&handle, &suffix);
        let id = format!("share:{id_seed}:{suffix}");
        // Idempotent re-claim: if this exact device already exists and belongs to the same
        // owner, return it (the caller becomes its output again — see Presence). Only a genuine
        // cross-owner name collision is a conflict. This lets a client re-attach after a refresh
        // instead of 409ing on its own device.
        if let Some(existing) = db(store::get_player(&mut conn, &id))? {
            if existing.owner_account_id == owner {
                return std::result::Result::Ok(ShareResult {
                    player: Player {
                        audio_blocked: self.output_health.is_blocked(&existing.id).then_some(true),
                        id: existing.id,
                        kind: PlayerKind::Shared,
                        name: existing.name,
                        node_id: None,
                        device_id: existing.output_device_id,
                        owner: existing.owner_account_id,
                    },
                });
            }
            return Err(err(409, "that device name is already taken on this server"));
        }
        if db(store::player_name_taken(&mut conn, &name))? {
            return Err(err(409, "that device name is already taken on this server"));
        }
        let player = models::Player {
            id,
            kind: "shared".to_string(),
            output_device_id: None,
            owner_account_id: owner.clone(),
            name: name.clone(),
            name_suffix: Some(suffix),
        };
        db(store::create_player(&mut conn, &player))?;
        // An account-owned share starts with the server default. Ownerless guest shares have
        // no owner to manage access, so they stay open.
        if owner.is_some()
            && db(store::get_setting(&mut conn, SHARE_DEFAULT_ACCESS_SETTING))?.as_deref()
                == Some("private")
        {
            db(store::set_share_access(
                &mut conn,
                &player.id,
                "selected",
                &[],
            ))?;
        }
        std::result::Result::Ok(ShareResult {
            player: Player {
                id: player.id,
                kind: PlayerKind::Shared,
                name,
                node_id: None,
                device_id: None,
                owner,
                // A device created by this call has not reported yet.
                audio_blocked: None,
            },
        })
    }

    fn disable_share(&self, ctx: &Ctx, input: DisableShareRequest) -> Result<Ok, ServiceError> {
        if matches!(ctx.identity, Identity::Node { .. }) {
            return Err(err(403, "satellites cannot remove outputs"));
        }
        let mut conn = self.conn()?;
        let player = db(store::get_player(&mut conn, &input.player_id))?
            .ok_or_else(|| err(404, "shared device not found"))?;
        if player.kind != "shared"
            || player.output_device_id.is_some()
            || player.name_suffix.is_none()
        {
            return Err(err(403, "only a browser-owned share can be removed"));
        }
        let owns_share = match &ctx.identity {
            Identity::User { account_id, .. } => {
                player.owner_account_id.as_deref() == Some(account_id)
            }
            Identity::Anonymous => {
                player.owner_account_id.is_none()
                    && (self.config.anonymous_jukebox
                        || (self.config.zero_account_guest_access
                            && db(store::count_accounts(&mut conn))? == 0))
            }
            Identity::Node { .. } => false,
        };
        if !owns_share {
            return Err(err(
                403,
                "only the browser-share owner can remove this device",
            ));
        }
        db(store::delete_player(&mut conn, &input.player_id))?;
        self.subs.drop_player(&input.player_id);
        self.nodes.drop_player(&input.player_id);
        self.presence.drop_player(&input.player_id);
        self.output_health.clear(&input.player_id);
        std::result::Result::Ok(Ok { ok: true })
    }

    fn get_share_access(
        &self,
        ctx: &Ctx,
        input: ShareAccessRequest,
    ) -> Result<ShareAccessInfo, ServiceError> {
        let mut conn = self.conn()?;
        let owner = require_share_owner(&mut conn, ctx, &input.player_id)?;
        share_access_info(&mut conn, &input.player_id, &owner)
    }

    fn set_share_access(
        &self,
        ctx: &Ctx,
        input: SetShareAccessRequest,
    ) -> Result<ShareAccessInfo, ServiceError> {
        let mut conn = self.conn()?;
        let owner = require_share_owner(&mut conn, ctx, &input.player_id)?;
        let mut account_ids = input.account_ids;
        account_ids.sort();
        account_ids.dedup();
        for account_id in &account_ids {
            if account_id == &owner {
                return Err(err(400, "the owner always has access to their own device"));
            }
            if db(store::get_account(&mut conn, account_id))?.is_none() {
                return Err(err(404, format!("account not found: {account_id}")));
            }
            if db(store::account_is_blocked(&mut conn, &owner, account_id))? {
                return Err(err(
                    400,
                    "unblock an account before you share a device with it",
                ));
            }
        }
        let access = match input.access {
            ShareAccess::Everyone => "everyone",
            ShareAccess::Selected => "selected",
        };
        db(store::set_share_access(
            &mut conn,
            &input.player_id,
            access,
            &account_ids,
        ))?;
        share_access_info(&mut conn, &input.player_id, &owner)
    }
}

/// The caller's account id when the caller owns this browser share.
fn require_share_owner(
    conn: &mut diesel::SqliteConnection,
    ctx: &Ctx,
    player_id: &str,
) -> Result<String, ServiceError> {
    let Identity::User { account_id, .. } = &ctx.identity else {
        return Err(err(401, "sign in to manage device sharing"));
    };
    let player = db(store::get_player(conn, player_id))?
        .ok_or_else(|| err(404, "shared device not found"))?;
    if player.kind != "shared"
        || player.output_device_id.is_some()
        || player.owner_account_id.as_deref() != Some(account_id.as_str())
    {
        return Err(err(
            403,
            "only the owner of a browser share can manage its access",
        ));
    }
    Ok(account_id.clone())
}

fn share_access_info(
    conn: &mut diesel::SqliteConnection,
    player_id: &str,
    owner: &str,
) -> Result<ShareAccessInfo, ServiceError> {
    let access = match db(store::share_access(conn, player_id))?.as_str() {
        "selected" => ShareAccess::Selected,
        _ => ShareAccess::Everyone,
    };
    let selected: HashSet<String> = db(store::share_account_ids(conn, player_id))?
        .into_iter()
        .collect();
    let blocked: HashSet<String> = db(store::blocked_account_ids(conn, owner))?
        .into_iter()
        .collect();
    let accounts = db(store::list_accounts(conn, 0, i64::MAX))?
        .into_iter()
        .filter(|account| account.id != owner && !blocked.contains(&account.id))
        .map(|account| ShareCandidate {
            selected: selected.contains(&account.id),
            account_id: account.id,
            handle: account.handle,
            display_name: account.display_name,
        })
        .collect();
    Ok(ShareAccessInfo {
        player_id: player_id.to_string(),
        access,
        accounts,
    })
}

fn validate_track_ids(
    conn: &mut diesel::SqliteConnection,
    track_ids: &[String],
) -> Result<(), ServiceError> {
    for track_id in track_ids {
        if db(store::get_track(conn, track_id))?.is_none() {
            return Err(err(404, format!("track not found: {track_id}")));
        }
    }
    Ok(())
}

fn queue_entries(queue: &[models::QueueItem]) -> Vec<(Option<i32>, String)> {
    queue
        .iter()
        .map(|item| (Some(item.id), item.track_id.clone()))
        .collect()
}

fn set_current_item(
    state: &mut models::PlayerStateRow,
    queue: &[models::QueueItem],
    index: Option<usize>,
) {
    state.current_index = index.map(|value| value as i32);
    state.current_queue_item_id = index.and_then(|value| queue.get(value)).map(|item| item.id);
}

fn normalize_current_item(state: &mut models::PlayerStateRow, queue: &[models::QueueItem]) {
    let index = state
        .current_queue_item_id
        .and_then(|id| queue.iter().position(|item| item.id == id))
        .or_else(|| {
            state
                .current_index
                .filter(|index| *index >= 0)
                .map(|index| index as usize)
                .filter(|index| *index < queue.len())
        });
    set_current_item(state, queue, index);
}

fn begin_playback(state: &mut models::PlayerStateRow, position_ms: u64) {
    state.status = "playing".to_string();
    state.position_ms = Some(position_ms.min(i64::MAX as u64) as i64);
    state.playback_id = Some(uuid::Uuid::now_v7().to_string());
    state.error = None;
}

fn load_directive(
    player_id: &str,
    state: &models::PlayerStateRow,
    queue: &[models::QueueItem],
) -> Option<NodeDirective> {
    let item_id = state.current_queue_item_id?;
    let item = queue.iter().find(|item| item.id == item_id)?;
    Some(NodeDirective::Variant0(DirLoad {
        op: "load".to_string(),
        player_id: player_id.to_string(),
        queue_item_id: item.id.max(0) as u64,
        playback_id: state.playback_id.clone()?,
        track_id: item.track_id.clone(),
        pref: StreamPref {
            max_bitrate_kbps: None,
            prefer_original: Some(false),
            transcode_codec: Some(TranscodeCodec::Aac),
        },
        position_ms: state.position_ms.map(|position| position.max(0) as u64),
    }))
}

fn select_next_index(
    state: &models::PlayerStateRow,
    queue: &[models::QueueItem],
    natural_completion: bool,
) -> Option<usize> {
    if queue.is_empty() {
        return None;
    }
    let current = state
        .current_queue_item_id
        .and_then(|id| queue.iter().position(|item| item.id == id))
        .or_else(|| state.current_index.map(|index| index.max(0) as usize))
        .unwrap_or(0)
        .min(queue.len() - 1);
    if natural_completion && state.repeat_mode == "one" {
        return Some(current);
    }
    if state.shuffle != 0 && queue.len() > 1 {
        let candidate = rand::thread_rng().gen_range(0..queue.len() - 1);
        return Some(if candidate >= current {
            candidate + 1
        } else {
            candidate
        });
    }
    if current + 1 < queue.len() {
        Some(current + 1)
    } else if state.repeat_mode == "all" {
        Some(0)
    } else {
        None
    }
}

fn matches_playback(state: &models::PlayerStateRow, playback_id: &str, queue_item_id: u64) -> bool {
    state.playback_id.as_deref() == Some(playback_id)
        && state.current_queue_item_id == i32::try_from(queue_item_id).ok()
}

fn save_queue_and_reload(
    conn: &mut diesel::SqliteConnection,
    player_id: &str,
    entries: &[(Option<i32>, String)],
) -> Result<Vec<models::QueueItem>, ServiceError> {
    db(store::set_queue_entries(conn, player_id, entries))?;
    db(store::queue_items(conn, player_id))
}

fn restore_player_undo(
    conn: &mut diesel::SqliteConnection,
    player_id: &str,
    current: &models::PlayerStateRow,
) -> Result<(models::PlayerStateRow, Vec<models::QueueItem>), ServiceError> {
    let saved = db(store::player_undo_state(conn, player_id))?
        .ok_or_else(|| err(409, "no queue change to undo"))?;
    let saved_queue = db(store::player_undo_queue(conn, player_id))?;
    let entries = saved_queue
        .iter()
        .map(|item| (Some(item.queue_item_id), item.track_id.clone()))
        .collect::<Vec<_>>();
    let queue = save_queue_and_reload(conn, player_id, &entries)?;
    let mut state = models::PlayerStateRow {
        player_id: player_id.to_string(),
        status: saved.status,
        current_index: None,
        position_ms: saved.position_ms,
        volume: current.volume,
        repeat_mode: current.repeat_mode.clone(),
        shuffle: current.shuffle,
        revision: current.revision.saturating_add(1),
        playback_id: saved.playback_id,
        current_queue_item_id: saved.current_queue_item_id,
        error: saved.error,
        listener_account_id: saved.listener_account_id,
    };
    normalize_current_item(&mut state, &queue);
    if state.status == "playing" && state.current_queue_item_id.is_some() {
        let position_ms = state.position_ms.unwrap_or(0).max(0) as u64;
        begin_playback(&mut state, position_ms);
    } else {
        state.playback_id = None;
    }
    db(store::clear_player_undo(conn, player_id))?;
    Ok((state, queue))
}

fn apply_player_command(
    app: &App,
    conn: &mut diesel::SqliteConnection,
    player_id: &str,
    command: &PlayerCommand,
    listener_account_id: Option<Option<&str>>,
) -> Result<(PlayerState, Option<NodeDirective>), ServiceError> {
    let mut state =
        db(store::get_state(conn, player_id))?.unwrap_or_else(|| default_player_state(player_id));
    let mut queue = db(store::queue_items(conn, player_id))?;
    normalize_current_item(&mut state, &queue);
    let mut directive = None;
    let mut changed = true;

    let saves_undo = matches!(
        command,
        PlayerCommand::Variant0(_)
            | PlayerCommand::Variant1(_)
            | PlayerCommand::Variant2(_)
            | PlayerCommand::Variant3(_)
            | PlayerCommand::Variant4(_)
            | PlayerCommand::Variant5(_)
            | PlayerCommand::Variant6(_)
            | PlayerCommand::Variant8(_)
    );
    if saves_undo {
        db(store::save_player_undo(conn, &state, &queue))?;
    }

    match command {
        PlayerCommand::Variant0(enqueue) => {
            validate_track_ids(conn, &enqueue.track_ids)?;
            let was_empty = queue.is_empty();
            let mut entries = queue_entries(&queue);
            let at = enqueue
                .at_index
                .map(|index| index as usize)
                .unwrap_or(entries.len())
                .min(entries.len());
            entries.splice(
                at..at,
                enqueue
                    .track_ids
                    .iter()
                    .cloned()
                    .map(|track_id| (None, track_id)),
            );
            queue = save_queue_and_reload(conn, player_id, &entries)?;
            if was_empty {
                set_current_item(&mut state, &queue, Some(0));
                state.position_ms = Some(0);
            } else {
                normalize_current_item(&mut state, &queue);
            }
        }
        PlayerCommand::Variant1(enqueue) => {
            validate_track_ids(conn, &enqueue.track_ids)?;
            let mut entries = queue_entries(&queue);
            let at = state
                .current_queue_item_id
                .and_then(|id| queue.iter().position(|item| item.id == id))
                .map(|index| index + 1)
                .unwrap_or(0);
            entries.splice(
                at..at,
                enqueue
                    .track_ids
                    .iter()
                    .cloned()
                    .map(|track_id| (None, track_id)),
            );
            queue = save_queue_and_reload(conn, player_id, &entries)?;
            if state.current_queue_item_id.is_none() {
                set_current_item(&mut state, &queue, Some(0));
                state.position_ms = Some(0);
            } else {
                normalize_current_item(&mut state, &queue);
            }
        }
        PlayerCommand::Variant2(remove) => {
            let index = remove.index as usize;
            if index >= queue.len() {
                return Err(err(400, "queue index is out of range"));
            }
            remove_queue_item(
                conn,
                player_id,
                &mut state,
                &mut queue,
                index,
                &mut directive,
            )?;
        }
        PlayerCommand::Variant3(remove) => {
            let id = i32::try_from(remove.queue_item_id)
                .map_err(|_| err(400, "queue item id is out of range"))?;
            let index = queue
                .iter()
                .position(|item| item.id == id)
                .ok_or_else(|| err(409, "queue item is no longer present"))?;
            remove_queue_item(
                conn,
                player_id,
                &mut state,
                &mut queue,
                index,
                &mut directive,
            )?;
        }
        PlayerCommand::Variant4(reorder) => {
            let from = reorder.from_index as usize;
            if from >= queue.len() {
                return Err(err(400, "queue index is out of range"));
            }
            let to = (reorder.to_index as usize).min(queue.len() - 1);
            let mut entries = queue_entries(&queue);
            let item = entries.remove(from);
            entries.insert(to, item);
            queue = save_queue_and_reload(conn, player_id, &entries)?;
            normalize_current_item(&mut state, &queue);
        }
        PlayerCommand::Variant5(moved) => {
            let item_id = i32::try_from(moved.queue_item_id)
                .map_err(|_| err(400, "queue item id is out of range"))?;
            let mut entries = queue_entries(&queue);
            let from = queue
                .iter()
                .position(|item| item.id == item_id)
                .ok_or_else(|| err(409, "queue item is no longer present"))?;
            let item = entries.remove(from);
            let to = match moved.before_queue_item_id {
                Some(before) => {
                    let before = i32::try_from(before)
                        .map_err(|_| err(400, "queue item id is out of range"))?;
                    entries
                        .iter()
                        .position(|entry| entry.0 == Some(before))
                        .ok_or_else(|| err(409, "destination queue item is no longer present"))?
                }
                None => entries.len(),
            };
            entries.insert(to, item);
            queue = save_queue_and_reload(conn, player_id, &entries)?;
            normalize_current_item(&mut state, &queue);
        }
        PlayerCommand::Variant6(_) => {
            queue = save_queue_and_reload(conn, player_id, &[])?;
            set_current_item(&mut state, &queue, None);
            state.status = "stopped".to_string();
            state.position_ms = Some(0);
            state.playback_id = None;
            state.error = None;
            directive = Some(NodeDirective::Variant3(DirStop {
                op: "stop".to_string(),
                player_id: player_id.to_string(),
            }));
        }
        PlayerCommand::Variant7(play) => {
            if queue.is_empty() {
                return Err(err(409, "queue is empty"));
            }
            let requested = if let Some(item_id) = play.queue_item_id {
                let id = i32::try_from(item_id)
                    .map_err(|_| err(400, "queue item id is out of range"))?;
                Some(
                    queue
                        .iter()
                        .position(|item| item.id == id)
                        .ok_or_else(|| err(409, "queue item is no longer present"))?,
                )
            } else {
                play.index.map(|index| index as usize)
            };
            let current = state.current_index.map(|index| index.max(0) as usize);
            let index = requested.or(current).unwrap_or(0);
            if index >= queue.len() {
                return Err(err(400, "queue index is out of range"));
            }
            let resume = requested.is_none() && state.status == "paused";
            set_current_item(&mut state, &queue, Some(index));
            let position_ms = if resume {
                state.position_ms.unwrap_or(0).max(0) as u64
            } else {
                0
            };
            begin_playback(&mut state, position_ms);
            if let Some(listener) = listener_account_id {
                state.listener_account_id = listener.map(str::to_string);
            }
            directive = load_directive(player_id, &state, &queue);
        }
        PlayerCommand::Variant8(replace) => {
            validate_track_ids(conn, &replace.track_ids)?;
            let entries = replace
                .track_ids
                .iter()
                .cloned()
                .map(|track_id| (None, track_id))
                .collect::<Vec<_>>();
            queue = save_queue_and_reload(conn, player_id, &entries)?;
            let index = replace.start_index.unwrap_or(0) as usize;
            if index >= queue.len() {
                return Err(err(400, "queue index is out of range"));
            }
            set_current_item(&mut state, &queue, Some(index));
            begin_playback(&mut state, replace.position_ms.unwrap_or(0));
            if let Some(listener) = listener_account_id {
                state.listener_account_id = listener.map(str::to_string);
            }
            directive = load_directive(player_id, &state, &queue);
        }
        PlayerCommand::Variant9(_) => {
            state.status = "paused".to_string();
            state.error = None;
            directive = Some(NodeDirective::Variant1(DirPause {
                op: "pause".to_string(),
                player_id: player_id.to_string(),
            }));
        }
        PlayerCommand::Variant10(_) => {
            if let Some(index) = select_next_index(&state, &queue, false) {
                set_current_item(&mut state, &queue, Some(index));
                begin_playback(&mut state, 0);
                if let Some(listener) = listener_account_id {
                    state.listener_account_id = listener.map(str::to_string);
                }
                directive = load_directive(player_id, &state, &queue);
            } else {
                state.status = "stopped".to_string();
                state.position_ms = Some(0);
                state.playback_id = None;
                directive = Some(NodeDirective::Variant3(DirStop {
                    op: "stop".to_string(),
                    player_id: player_id.to_string(),
                }));
            }
        }
        PlayerCommand::Variant11(_) => {
            if queue.is_empty() {
                return Err(err(409, "queue is empty"));
            }
            let current = state.current_index.unwrap_or(0).max(0) as usize;
            set_current_item(&mut state, &queue, Some(current.saturating_sub(1)));
            begin_playback(&mut state, 0);
            if let Some(listener) = listener_account_id {
                state.listener_account_id = listener.map(str::to_string);
            }
            directive = load_directive(player_id, &state, &queue);
        }
        PlayerCommand::Variant12(seek) => {
            if state.current_queue_item_id.is_none() {
                return Err(err(409, "no current queue item"));
            }
            begin_playback(&mut state, seek.position_ms);
            directive = load_directive(player_id, &state, &queue);
        }
        PlayerCommand::Variant13(volume) => {
            state.volume = volume.volume.min(100) as i32;
            directive = Some(NodeDirective::Variant4(DirVolume {
                op: "volume".to_string(),
                player_id: player_id.to_string(),
                volume: volume.volume.min(100),
            }));
        }
        PlayerCommand::Variant14(mode) => {
            state.repeat_mode = repeat_mode_str(&mode.repeat_mode).to_string();
        }
        PlayerCommand::Variant15(shuffle) => {
            state.shuffle = i32::from(shuffle.shuffle);
        }
        PlayerCommand::Variant16(_) => {
            let restored = restore_player_undo(conn, player_id, &state)?;
            state = restored.0;
            queue = restored.1;
            directive = if state.status == "playing" {
                load_directive(player_id, &state, &queue)
            } else if state.status == "paused" {
                Some(NodeDirective::Variant1(DirPause {
                    op: "pause".to_string(),
                    player_id: player_id.to_string(),
                }))
            } else {
                Some(NodeDirective::Variant3(DirStop {
                    op: "stop".to_string(),
                    player_id: player_id.to_string(),
                }))
            };
        }
        PlayerCommand::Variant17(completed) => {
            if !matches_playback(&state, &completed.playback_id, completed.queue_item_id) {
                changed = false;
            } else {
                record_completed_item(conn, &state, &queue)?;
                if let Some(index) = select_next_index(&state, &queue, true) {
                    set_current_item(&mut state, &queue, Some(index));
                    begin_playback(&mut state, 0);
                    directive = load_directive(player_id, &state, &queue);
                } else {
                    state.status = "stopped".to_string();
                    state.position_ms = Some(0);
                    state.playback_id = None;
                }
            }
        }
        PlayerCommand::Variant18(failed) => {
            if !matches_playback(&state, &failed.playback_id, failed.queue_item_id) {
                changed = false;
            } else {
                state.status = "stopped".to_string();
                state.playback_id = None;
                state.error = Some(failed.error.clone());
            }
        }
        PlayerCommand::Variant19(observed) => {
            if !matches_playback(&state, &observed.playback_id, observed.queue_item_id) {
                changed = false;
            } else {
                state.status = status_str(&observed.status).to_string();
                state.position_ms = Some(observed.position_ms.min(i64::MAX as u64) as i64);
                state.error = None;
                let _ = record_player_progress(conn, &state, &queue, false)?;
            }
        }
    }

    if changed {
        if !matches!(command, PlayerCommand::Variant16(_)) {
            state.revision = state.revision.saturating_add(1);
        }
        db(store::upsert_state(conn, &state))?;
    }
    let wire = app.load_player_state(conn, player_id)?;
    Ok((wire, directive))
}

fn remove_queue_item(
    conn: &mut diesel::SqliteConnection,
    player_id: &str,
    state: &mut models::PlayerStateRow,
    queue: &mut Vec<models::QueueItem>,
    index: usize,
    directive: &mut Option<NodeDirective>,
) -> Result<(), ServiceError> {
    let removed_current = state.current_queue_item_id == Some(queue[index].id);
    let mut entries = queue_entries(queue);
    entries.remove(index);
    *queue = save_queue_and_reload(conn, player_id, &entries)?;
    if queue.is_empty() {
        set_current_item(state, queue, None);
        state.status = "stopped".to_string();
        state.position_ms = Some(0);
        state.playback_id = None;
        *directive = Some(NodeDirective::Variant3(DirStop {
            op: "stop".to_string(),
            player_id: player_id.to_string(),
        }));
    } else if removed_current {
        set_current_item(state, queue, Some(index.min(queue.len() - 1)));
        state.position_ms = Some(0);
        state.playback_id = None;
        if state.status == "playing" {
            begin_playback(state, 0);
            *directive = load_directive(player_id, state, queue);
        }
    } else {
        normalize_current_item(state, queue);
    }
    Ok(())
}

fn record_completed_item(
    conn: &mut diesel::SqliteConnection,
    state: &models::PlayerStateRow,
    queue: &[models::QueueItem],
) -> Result<(), ServiceError> {
    let Some(account_id) = state.listener_account_id.as_deref() else {
        return Ok(());
    };
    let Some(item_id) = state.current_queue_item_id else {
        return Ok(());
    };
    let Some(item) = queue.iter().find(|item| item.id == item_id) else {
        return Ok(());
    };
    let Some(track) = db(store::get_track(conn, &item.track_id))? else {
        return Ok(());
    };
    let _ = db(store::insert_listen(conn, account_id, &track.id))?;
    let _ = record_player_progress(conn, state, queue, true)?;
    Ok(())
}

fn record_player_progress(
    conn: &mut diesel::SqliteConnection,
    state: &models::PlayerStateRow,
    queue: &[models::QueueItem],
    completed: bool,
) -> Result<bool, ServiceError> {
    let Some(account_id) = state.listener_account_id.as_deref() else {
        return Ok(false);
    };
    let Some(item_id) = state.current_queue_item_id else {
        return Ok(false);
    };
    let Some(item) = queue.iter().find(|item| item.id == item_id) else {
        return Ok(false);
    };
    let Some(track) = db(store::get_track(conn, &item.track_id))? else {
        return Ok(false);
    };
    if track.library_id != "lib:audiobook" {
        return Ok(false);
    }
    let position = if completed {
        track.duration_ms.max(0)
    } else {
        state
            .position_ms
            .unwrap_or(0)
            .clamp(0, track.duration_ms.max(0))
    };
    if !completed {
        let existing = db(store::audiobook_progress_for_tracks(
            conn,
            account_id,
            std::slice::from_ref(&track.id),
        ))?;
        if existing
            .first()
            .is_some_and(|saved| (saved.position_ms - position).abs() < 10_000)
        {
            return Ok(false);
        }
    }
    db(store::upsert_audiobook_progress(
        conn,
        &models::AudiobookProgress {
            account_id: account_id.to_string(),
            track_id: track.id,
            position_ms: position,
            completed: i32::from(completed),
            updated_at: Utc::now().to_rfc3339(),
        },
    ))?;
    Ok(true)
}

// ================================================================== MediaService

impl MediaService for App {
    type Context = Ctx;

    fn stream(&self, _ctx: &Ctx, msg: MediaControl) -> Result<(), ServiceError> {
        // Inbound control entry. The demux/transcode → chunk push loop is driven by the
        // transport (§5); this validates the control and (for `open`) that the track exists.
        if let MediaControl::Variant0(open) = &msg {
            let mut conn = self.conn()?;
            let track = db(store::get_track(&mut conn, &open.track_id))?
                .ok_or_else(|| err(404, "track not found"))?;
            let plan = media::plan_stream(&self.config, &track, &open.pref);
            log::debug!(
                "media open {}: {}",
                track.id,
                if plan.transcode.is_some() {
                    "transcode"
                } else {
                    "direct"
                }
            );
        }
        std::result::Result::Ok(())
    }
}

// ================================================================== ChangeService

impl ChangeService for App {
    type Context = Ctx;

    fn watch(&self, _ctx: &Ctx, _msg: WatchChangesRequest) -> Result<(), ServiceError> {
        // The transport owns the connection sender and applies this subscription request.
        Ok(())
    }
}

// ================================================================== NodeService

impl NodeService for App {
    type Context = Ctx;

    fn register(
        &self,
        ctx: &Ctx,
        input: RegisterNodeRequest,
    ) -> Result<RegisterNodeResponse, ServiceError> {
        if !matches!(ctx.identity, Identity::Node { .. }) {
            return Err(err(401, "node token required"));
        }
        let mut conn = self.conn()?;
        let authenticated_id = match &ctx.identity {
            Identity::Node { node_id } => node_id.clone(),
            _ => unreachable!(),
        };
        let node_id = if authenticated_id.starts_with("pending:") {
            format!("sat:{}", input.hostname)
        } else {
            format!("sat:{authenticated_id}")
        };
        let token_record = db(store::satellite_by_id(&mut conn, &authenticated_id))?;
        let friendly_name = token_record
            .as_ref()
            .map(|token| token.name.clone())
            .unwrap_or_else(|| input.hostname.clone());
        let audio = if input.outputs.is_empty() {
            "none"
        } else {
            "some"
        };
        let node = models::Node {
            id: node_id.clone(),
            kind: "satellite".to_string(),
            hostname: input.hostname.clone(),
            friendly_name,
            token_sha256: match &ctx.identity {
                Identity::Node { node_id } if node_id.starts_with("pending:") => {
                    Some(node_id.trim_start_matches("pending:").to_string())
                }
                _ => token_record
                    .as_ref()
                    .map(|token| token.token_sha256.clone()),
            },
            platform: input.platform,
            arch: input.arch,
            audio_outputs: audio.to_string(),
            last_seen: Some(Utc::now().to_rfc3339()),
        };
        db(store::upsert_node(&mut conn, &node))?;

        let mut players = Vec::new();
        for out in &input.outputs {
            let dev = models::OutputDevice {
                id: format!("{}:{}", node_id, out.os_device_id),
                node_id: node_id.clone(),
                os_device_id: out.os_device_id.clone(),
                friendly_name: out
                    .friendly_name
                    .clone()
                    .unwrap_or_else(|| out.os_device_id.clone()),
                is_default: i32::from(out.is_default),
                enabled: token_record
                    .as_ref()
                    .map_or(1, |token| token.default_enabled),
            };
            let inserted = db(store::upsert_device(&mut conn, &dev))?;
            if inserted {
                let defaults = if token_record.is_some() {
                    db(store::satellite_group_ids(&mut conn, &authenticated_id))?
                } else {
                    vec!["everyone".to_string()]
                };
                db(store::set_device_access(
                    &mut conn,
                    &dev.id,
                    dev.enabled != 0,
                    &defaults,
                ))?;
            }
            if !db(store::device_by_id(&mut conn, &dev.id))?
                .is_some_and(|device| device.enabled != 0)
            {
                continue;
            }
            let player = models::Player {
                id: format!("player:{}", dev.id),
                kind: "shared".to_string(),
                output_device_id: Some(dev.id.clone()),
                owner_account_id: None,
                name: format!("{} · {}", node.friendly_name, dev.friendly_name),
                name_suffix: None,
            };
            db(store::create_player(&mut conn, &player))?;
            // Registration starts a fresh node session, so anything the previous one reported
            // about this output is stale. The new session reports its own state.
            self.output_health.clear(&player.id);
            players.push(Player {
                id: player.id,
                kind: PlayerKind::Shared,
                name: player.name,
                node_id: Some(node_id.clone()),
                device_id: Some(dev.id),
                owner: None,
                audio_blocked: None,
            });
        }

        std::result::Result::Ok(RegisterNodeResponse { node_id, players })
    }

    fn session(&self, ctx: &Ctx, msg: NodeReport) -> Result<(), ServiceError> {
        if !matches!(ctx.identity, Identity::Node { .. }) {
            return Err(err(401, "node token required"));
        }
        self.record_node_report(msg)?;
        std::result::Result::Ok(())
    }
}

// ================================================================== AdminService

impl AdminService for App {
    type Context = Ctx;

    fn list_accounts(&self, ctx: &Ctx, input: Page) -> Result<ListAccountsResponse, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        let (off, lim) = page(input.offset, input.limit);
        let accounts = db(store::list_accounts(&mut conn, off, lim))?
            .into_iter()
            .map(|account| map_account(&mut conn, account))
            .collect::<Result<Vec<_>, _>>()?;
        std::result::Result::Ok(ListAccountsResponse { accounts })
    }

    fn set_library_editor(
        &self,
        ctx: &Ctx,
        input: SetLibraryEditorRequest,
    ) -> Result<Ok, ServiceError> {
        let mut conn = self.conn()?;
        let Identity::User { account_id, .. } = &ctx.identity else {
            return Err(err(401, "admin authentication required"));
        };
        if !db(store::get_account(&mut conn, account_id))?
            .is_some_and(|account| account.role == "admin")
        {
            return Err(err(403, "admin authentication required"));
        }
        let target = db(store::get_account(&mut conn, &input.account_id))?
            .ok_or_else(|| err(404, "account not found"))?;
        if target.role != "member" {
            return Err(err(
                400,
                "Only members need this permission. Administrators already have it.",
            ));
        }
        db(crate::artwork::set_editor(
            &mut conn,
            &input.account_id,
            input.enabled,
        ))?;
        Ok(Ok { ok: true })
    }

    fn set_role(&self, ctx: &Ctx, input: SetRoleRequest) -> Result<Account, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        db(store::set_role(
            &mut conn,
            &input.account_id,
            role_str(&input.role),
        ))?;
        let a = db(store::get_account(&mut conn, &input.account_id))?
            .ok_or_else(|| err(404, "account not found"))?;
        map_account(&mut conn, a)
    }

    fn delete_account(
        &self,
        ctx: &Ctx,
        input: AdminDeleteAccountRequest,
    ) -> Result<Ok, ServiceError> {
        if !matches!(&ctx.identity, Identity::User { role, .. } if role == "admin") {
            return Err(match ctx.identity {
                Identity::Anonymous => err(401, "admin authentication required"),
                _ => err(403, "admin role required"),
            });
        }
        let mut conn = self.conn()?;
        let account = db(store::get_account(&mut conn, &input.account_id))?
            .ok_or_else(|| err(404, "account not found"))?;
        if input.confirmation_handle != account.handle {
            return Err(err(400, "confirmation handle does not match"));
        }
        let music_root = self.config.music_dir.as_deref().unwrap_or(Path::new("."));
        crate::deletion::delete_account(&mut conn, music_root, &input.account_id).map_err(
            |error| match error {
                crate::deletion::DeletionError::AccountNotFound => err(404, error.to_string()),
                crate::deletion::DeletionError::LastAdmin => err(409, error.to_string()),
                _ => internal(error),
            },
        )?;
        Ok(Ok { ok: true })
    }

    fn trust_domain(
        &self,
        ctx: &Ctx,
        input: TrustDomainRequest,
    ) -> Result<TrustedDomains, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        let selector = crate::auth::local_rp::parse_selector(&input.domain)
            .map_err(|e| err(400, e.to_string()))?;
        if selector.handle.is_some() {
            return Err(err(400, "trust-domain accepts a domain, not a handle"));
        }
        db(store::add_trusted_domain(&mut conn, &selector.domain))?;
        db(store::add_linkkeys_trust(
            &mut conn,
            &selector.domain,
            None,
            "admin",
        ))?;
        std::result::Result::Ok(TrustedDomains {
            domains: db(store::list_trusted_domains(&mut conn))?,
        })
    }

    fn list_trusted_domains(
        &self,
        ctx: &Ctx,
        _input: Page,
    ) -> Result<TrustedDomains, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        std::result::Result::Ok(TrustedDomains {
            domains: db(store::list_trusted_domains(&mut conn))?,
        })
    }

    fn list_trusted_identities(
        &self,
        ctx: &Ctx,
        _input: Page,
    ) -> Result<TrustedIdentities, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        Ok(TrustedIdentities {
            identities: db(store::list_linkkeys_trust(&mut conn))?
                .into_iter()
                .map(map_trusted_identity)
                .collect(),
        })
    }

    fn trust_identity(
        &self,
        ctx: &Ctx,
        input: TrustIdentityRequest,
    ) -> Result<TrustedIdentities, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        let selector = crate::auth::local_rp::parse_selector(&input.identity)
            .map_err(|error| err(400, error.to_string()))?;
        db(store::add_linkkeys_trust(
            &mut conn,
            &selector.domain,
            selector.handle.as_deref(),
            "admin",
        ))?;
        drop(conn);
        self.list_trusted_identities(
            ctx,
            Page {
                offset: None,
                limit: None,
            },
        )
    }

    fn revoke_trusted_identity(
        &self,
        ctx: &Ctx,
        input: RevokeTrustedIdentityRequest,
    ) -> Result<TrustedIdentities, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        let selector = crate::auth::local_rp::parse_selector(&input.identity)
            .map_err(|error| err(400, error.to_string()))?;
        let removed = db(store::remove_linkkeys_trust(
            &mut conn,
            &selector.domain,
            selector.handle.as_deref(),
        ))?;
        if removed == 0 {
            return Err(err(
                409,
                "configured identities must be removed from ICHOI_LINKKEYS_TRUSTED_IDENTITIES",
            ));
        }
        drop(conn);
        self.list_trusted_identities(
            ctx,
            Page {
                offset: None,
                limit: None,
            },
        )
    }

    fn list_nodes(&self, ctx: &Ctx, _input: Page) -> Result<ListNodesResponse, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        let mut nodes = Vec::new();
        for n in db(store::list_nodes(&mut conn))? {
            let mut devices = Vec::new();
            for d in db(store::devices_for_node(&mut conn, &n.id))? {
                let group_ids = db(store::device_group_ids(&mut conn, &d.id))?;
                devices.push(DeviceInfo {
                    id: d.id,
                    os_device_id: d.os_device_id,
                    friendly_name: d.friendly_name,
                    is_default: d.is_default != 0,
                    enabled: d.enabled != 0,
                    group_ids,
                });
            }
            nodes.push(NodeInfo {
                id: n.id,
                kind: match n.kind.as_str() {
                    "core" => NodeKind::Core,
                    "client" => NodeKind::Client,
                    _ => NodeKind::Satellite,
                },
                hostname: n.hostname,
                friendly_name: n.friendly_name,
                platform: n.platform,
                arch: n.arch,
                last_seen: n.last_seen.as_deref().map(parse_dt),
                audio_outputs: if n.audio_outputs == "some" {
                    AudioOutputsState::Some
                } else {
                    AudioOutputsState::None
                },
                devices,
            });
        }
        std::result::Result::Ok(ListNodesResponse { nodes })
    }

    fn rename_node(&self, ctx: &Ctx, input: RenameNodeRequest) -> Result<NodeInfo, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        if db(store::rename_node(
            &mut conn,
            &input.node_id,
            &input.friendly_name,
        ))? == 0
        {
            return Err(err(404, "node not found"));
        }
        drop(conn);
        // Re-read via list (small N); simpler than a dedicated getter for pre-alpha.
        self.list_nodes(
            ctx,
            Page {
                offset: None,
                limit: None,
            },
        )?
        .nodes
        .into_iter()
        .find(|n| n.id == input.node_id)
        .ok_or_else(|| err(404, "node not found"))
    }

    fn rename_device(
        &self,
        ctx: &Ctx,
        input: RenameDeviceRequest,
    ) -> Result<DeviceInfo, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        if db(store::rename_device(
            &mut conn,
            &input.device_id,
            &input.friendly_name,
        ))? == 0
        {
            return Err(err(404, "device not found"));
        }
        let device = db(store::device_by_id(&mut conn, &input.device_id))?
            .ok_or_else(|| err(404, "device not found"))?;
        Ok(DeviceInfo {
            id: device.id,
            os_device_id: device.os_device_id,
            friendly_name: device.friendly_name,
            is_default: device.is_default != 0,
            enabled: device.enabled != 0,
            group_ids: db(store::device_group_ids(&mut conn, &input.device_id))?,
        })
    }

    fn set_device_access(
        &self,
        ctx: &Ctx,
        input: SetDeviceAccessRequest,
    ) -> Result<DeviceInfo, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        if db(store::set_device_access(
            &mut conn,
            &input.device_id,
            input.enabled,
            &input.group_ids,
        ))? == 0
        {
            return Err(err(404, "output device not found"));
        }
        let device = db(store::device_by_id(&mut conn, &input.device_id))?
            .ok_or_else(|| err(404, "output device not found"))?;
        if !input.enabled {
            if let Some(player) = db(store::player_for_device(&mut conn, &input.device_id))? {
                self.subs.drop_player(&player.id);
                self.nodes.drop_player(&player.id);
                self.output_health.clear(&player.id);
            }
        }
        Ok(DeviceInfo {
            id: device.id,
            os_device_id: device.os_device_id,
            friendly_name: device.friendly_name,
            is_default: device.is_default != 0,
            enabled: device.enabled != 0,
            group_ids: db(store::device_group_ids(&mut conn, &input.device_id))?,
        })
    }

    fn list_groups(&self, ctx: &Ctx, _input: Page) -> Result<ListGroupsResponse, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        let mut groups = Vec::new();
        for group in db(store::list_access_groups(&mut conn))? {
            groups.push(GroupInfo {
                member_account_ids: db(store::group_member_ids(&mut conn, &group.id))?,
                id: group.id,
                name: group.name,
            });
        }
        Ok(ListGroupsResponse { groups })
    }

    fn create_group(
        &self,
        ctx: &Ctx,
        input: CreateGroupRequest,
    ) -> Result<GroupInfo, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        let name = input.name.trim();
        if name.is_empty() {
            return Err(err(400, "group name cannot be empty"));
        }
        let id = format!("group:{}", &auth::sha256_hex(name)[..16]);
        db(store::create_access_group(
            &mut conn,
            &models::AccessGroup {
                id: id.clone(),
                name: name.to_string(),
            },
        ))?;
        Ok(GroupInfo {
            id,
            name: name.to_string(),
            member_account_ids: Vec::new(),
        })
    }

    fn set_group_members(
        &self,
        ctx: &Ctx,
        input: SetGroupMembersRequest,
    ) -> Result<GroupInfo, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        if input.group_id == "everyone" {
            return Err(err(400, "the Everyone group has implicit membership"));
        }
        db(store::set_group_members(
            &mut conn,
            &input.group_id,
            &input.member_account_ids,
        ))?;
        let group = db(store::list_access_groups(&mut conn))?
            .into_iter()
            .find(|group| group.id == input.group_id)
            .ok_or_else(|| err(404, "group not found"))?;
        Ok(GroupInfo {
            id: group.id,
            name: group.name,
            member_account_ids: input.member_account_ids,
        })
    }

    fn delete_group(&self, ctx: &Ctx, input: DeleteGroupRequest) -> Result<Ok, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        if input.group_id == "everyone" {
            return Err(err(400, "the Everyone group cannot be deleted"));
        }
        if db(store::delete_access_group(&mut conn, &input.group_id))? == 0 {
            return Err(err(404, "group not found"));
        }
        Ok(Ok { ok: true })
    }

    fn list_satellite_tokens(
        &self,
        ctx: &Ctx,
        _input: Page,
    ) -> Result<ListSatelliteTokensResponse, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        let mut satellites = Vec::new();
        for satellite in db(store::list_satellites(&mut conn))? {
            let group_ids = db(store::satellite_group_ids(&mut conn, &satellite.id))?;
            satellites.push(SatelliteTokenInfo {
                id: satellite.id,
                name: satellite.name,
                default_enabled: satellite.default_enabled != 0,
                default_group_ids: group_ids,
                created_at: parse_dt(&satellite.created_at),
            });
        }
        Ok(ListSatelliteTokensResponse { satellites })
    }

    fn create_node_token(
        &self,
        ctx: &Ctx,
        input: CreateNodeTokenRequest,
    ) -> Result<NodeTokenResult, ServiceError> {
        let minted = auth::mint_token();
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        let name = input.label.as_deref().unwrap_or("Satellite").trim();
        if name.is_empty() {
            return Err(err(400, "satellite name cannot be empty"));
        }
        let id = format!("destination:{}", &minted.sha256_hex[..16]);
        let created_at = Utc::now().to_rfc3339();
        let row = models::SatelliteToken {
            id: id.clone(),
            name: name.to_string(),
            token_sha256: minted.sha256_hex,
            default_enabled: i32::from(input.default_enabled),
            created_at: created_at.clone(),
        };
        db(store::create_satellite(
            &mut conn,
            &row,
            &input.default_group_ids,
        ))?;
        std::result::Result::Ok(NodeTokenResult {
            token: minted.token,
            fingerprints: Vec::new(),
            satellite: SatelliteTokenInfo {
                id,
                name: name.to_string(),
                default_enabled: input.default_enabled,
                default_group_ids: input.default_group_ids,
                created_at: parse_dt(&created_at),
            },
        })
    }

    fn revoke_satellite_token(
        &self,
        ctx: &Ctx,
        input: RevokeSatelliteTokenRequest,
    ) -> Result<Ok, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        if db(store::delete_satellite(&mut conn, &input.satellite_id))? == 0 {
            return Err(err(404, "satellite destination not found"));
        }
        Ok(Ok { ok: true })
    }

    fn import_track(
        &self,
        ctx: &Ctx,
        input: ImportTrackRequest,
    ) -> Result<ImportResult, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        let relative = safe_import_path(&input.root_relative_path)?;
        let library_kind = input.library.clone().unwrap_or(Library::Music);
        let library_id = library_id(Some(library_kind.clone()));
        let root = match library_kind {
            Library::Music => self.config.music_dir.as_ref(),
            Library::Audiobook => self.config.audiobook_dir.as_ref(),
        }
        .ok_or_else(|| err(503, "destination library is not configured"))?;
        let actual_hash = content_hash(&input.data);
        if input
            .content_hash
            .as_ref()
            .is_some_and(|expected| actual_hash != expected.to_ascii_lowercase())
        {
            return Err(err(400, "content hash does not match import data"));
        }
        if let Some(existing) = db(store::track_by_library_content_hash(
            &mut conn,
            library_id,
            &actual_hash,
        ))? {
            let track = map_track(&existing);
            return Ok(ImportResult {
                imported: false,
                track_id: Some(track.id.clone()),
                track: Some(track),
                skipped_existing: true,
            });
        }
        let dest = crate::federation::destination_path(root, &relative)?;
        if dest.exists() {
            let existing_data = std::fs::read(&dest).map_err(internal)?;
            if content_hash(&existing_data) != actual_hash {
                return Err(err(409, "a different file already uses the import path"));
            }
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(internal)?;
        }
        let imported = !dest.exists();
        if imported {
            let temporary = dest.with_extension(format!(
                "{}.ichoi-import-{}",
                dest.extension()
                    .and_then(|value| value.to_str())
                    .unwrap_or("tmp"),
                uuid::Uuid::now_v7()
            ));
            std::fs::write(&temporary, &input.data).map_err(internal)?;
            if let Err(error) = std::fs::hard_link(&temporary, &dest) {
                let _ = std::fs::remove_file(&temporary);
                return Err(internal(error));
            }
            let _ = std::fs::remove_file(&temporary);
        }
        db(store::upsert_library(
            &mut conn,
            &models::Library {
                id: library_id.to_string(),
                kind: match library_kind {
                    Library::Music => "music".to_string(),
                    Library::Audiobook => "audiobook".to_string(),
                },
                path: root.to_string_lossy().into_owned(),
            },
        ))?;
        let indexed = match crate::scan::index_imported_file(
            &mut conn,
            library_id,
            root,
            &dest,
            self.config.album_subfolder_flat,
            &self.config.album_subfolder_words,
        ) {
            Ok(track) => track,
            Err(error) => {
                if imported {
                    let _ = std::fs::remove_file(&dest);
                }
                return Err(internal(error));
            }
        };
        db(store::set_track_content_hash(
            &mut conn,
            &indexed.id,
            &actual_hash,
        ))?;
        let mut indexed = indexed;
        indexed.content_hash = Some(actual_hash);
        let track = map_track(&indexed);
        Ok(ImportResult {
            imported,
            track_id: Some(track.id.clone()),
            track: Some(track),
            skipped_existing: !imported,
        })
    }

    fn begin_import(
        &self,
        ctx: &Ctx,
        input: BeginImportRequest,
    ) -> Result<BeginImportResult, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        self.imports
            .begin(&self.config, &mut conn, transfer_owner(ctx), input)
    }

    fn import_chunk(&self, ctx: &Ctx, input: ImportChunkRequest) -> Result<Ok, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        drop(conn);
        self.imports.chunk(&transfer_owner(ctx), input)
    }

    fn finish_import(
        &self,
        ctx: &Ctx,
        input: FinishImportRequest,
    ) -> Result<ImportResult, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        self.imports
            .finish(&self.config, &mut conn, &transfer_owner(ctx), input)
    }

    fn cancel_import(&self, ctx: &Ctx, input: CancelImportRequest) -> Result<Ok, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        drop(conn);
        self.imports.cancel(&transfer_owner(ctx), input)
    }

    fn get_settings(&self, _ctx: &Ctx, _input: Page) -> Result<Settings, ServiceError> {
        let mut conn = self.conn()?;
        let entries = db(store::all_settings(&mut conn))?
            .into_iter()
            .map(|s| (s.key, s.value))
            .collect();
        std::result::Result::Ok(Settings { entries })
    }

    fn set_setting(&self, ctx: &Ctx, input: SetSettingRequest) -> Result<Settings, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        if matches!(
            input.key.as_str(),
            crate::music_folders::COLLECTIONS | crate::music_folders::HEADINGS
        ) {
            crate::music_folders::paths(&input.value).map_err(|e| err(400, e.to_string()))?;
        }
        db(store::set_setting(&mut conn, &input.key, &input.value))?;
        drop(conn);
        self.get_settings(
            ctx,
            Page {
                offset: None,
                limit: None,
            },
        )
    }

    fn resync_library(&self, ctx: &Ctx, _input: Page) -> Result<LibraryResyncStatus, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        drop(conn);
        match self.start_library_scan().map_err(internal)? {
            crate::app::ScanStart::Started => Ok(LibraryResyncStatus {
                running: true,
                started: true,
            }),
            crate::app::ScanStart::AlreadyRunning => Ok(LibraryResyncStatus {
                running: true,
                started: false,
            }),
            crate::app::ScanStart::NoLibraries => {
                Err(err(503, "no configured library directory is available"))
            }
        }
    }

    fn get_resync_status(
        &self,
        ctx: &Ctx,
        _input: Page,
    ) -> Result<LibraryResyncStatus, ServiceError> {
        let mut conn = self.conn()?;
        require_admin_or_guest_instance(ctx, &mut conn, self.config.zero_account_guest_access)?;
        Ok(LibraryResyncStatus {
            running: self.library_scan_running(),
            started: false,
        })
    }

    fn list_content_reports(
        &self,
        ctx: &Ctx,
        input: Page,
    ) -> Result<ListContentReportsResponse, ServiceError> {
        if !matches!(&ctx.identity, Identity::User { role, .. } if role == "admin") {
            return Err(match ctx.identity {
                Identity::Anonymous => err(401, "admin authentication required"),
                _ => err(403, "admin role required"),
            });
        }
        let mut conn = self.conn()?;
        let (offset, limit) = page(input.offset, input.limit);
        let reports = db(store::list_content_reports(&mut conn, offset, limit))?
            .into_iter()
            .map(map_content_report)
            .collect();
        let total = db(store::count_content_reports(&mut conn))?.max(0) as u64;
        Ok(ListContentReportsResponse { reports, total })
    }

    fn update_content_report_status(
        &self,
        ctx: &Ctx,
        input: UpdateContentReportStatusRequest,
    ) -> Result<ContentReport, ServiceError> {
        if !matches!(&ctx.identity, Identity::User { role, .. } if role == "admin") {
            return Err(match ctx.identity {
                Identity::Anonymous => err(401, "admin authentication required"),
                _ => err(403, "admin role required"),
            });
        }
        let mut conn = self.conn()?;
        let resolved_at =
            (!matches!(input.status, ContentReportStatus::Open)).then(|| Utc::now().to_rfc3339());
        let changed = db(store::update_content_report_status(
            &mut conn,
            &input.report_id,
            content_report_status_str(&input.status),
            resolved_at.as_deref(),
        ))?;
        if changed == 0 {
            return Err(err(404, "report not found"));
        }
        db(store::get_content_report(&mut conn, &input.report_id))?
            .map(map_content_report)
            .ok_or_else(|| err(404, "report not found"))
    }
}
