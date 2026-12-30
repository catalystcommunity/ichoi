//! Generated types from CSIL specification

#![allow(clippy::large_enum_variant)]

/// Returned by a generated `validate` method when a field violates one of its
/// CSIL constraints. `field` names the offending field; `message` explains.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidationError {
    pub field: String,
    pub message: String,
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "validation failed for `{}`: {}",
            self.field, self.message
        )
    }
}

impl std::error::Error for ValidationError {}

pub type AccountId = String;

pub type Handle = String;

pub type TrackId = String;

pub type AlbumId = String;

pub type ArtistId = String;

pub type PlaylistId = String;

pub type ContentReportId = String;

pub type NodeId = String;

pub type DeviceId = String;

pub type PlayerId = String;

/// Role variants
#[derive(Debug, Clone, PartialEq)]
pub enum Role {
    Admin,
    Member,
    Guest,
}

/// PlayerStatus variants
#[derive(Debug, Clone, PartialEq)]
pub enum PlayerStatus {
    Stopped,
    Playing,
    Paused,
}

/// RepeatMode variants
#[derive(Debug, Clone, PartialEq)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

/// NodeEvent variants
#[derive(Debug, Clone, PartialEq)]
pub enum NodeEvent {
    Ready,
    State,
    Completed,
    Failed,
}

/// Codec variants
#[derive(Debug, Clone, PartialEq)]
pub enum Codec {
    Mp3,
    Aac,
    Vorbis,
    Flac,
    Alac,
    Opus,
    Wav,
    Wma,
}

/// TranscodeCodec variants
#[derive(Debug, Clone, PartialEq)]
pub enum TranscodeCodec {
    Aac,
    Mp3,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StreamPref {
    pub max_bitrate_kbps: Option<u64>,
    /// default: false
    pub prefer_original: Option<bool>,
    /// default: "aac"
    pub transcode_codec: Option<TranscodeCodec>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// default: 0
    pub offset: Option<u64>,
    /// default: 100
    pub limit: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ok {
    pub ok: bool,
}

/// ContentReportTargetType variants
#[derive(Debug, Clone, PartialEq)]
pub enum ContentReportTargetType {
    Playlist,
    Account,
}

/// ContentReportReason variants
#[derive(Debug, Clone, PartialEq)]
pub enum ContentReportReason {
    ObjectionableContent,
    Harassment,
    Spam,
    Other,
}

/// ContentReportStatus variants
#[derive(Debug, Clone, PartialEq)]
pub enum ContentReportStatus {
    Open,
    Resolved,
    Dismissed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContentReport {
    pub id: ContentReportId,
    pub reporter_account_id: AccountId,
    pub target_type: ContentReportTargetType,
    pub target_id: String,
    pub reason: ContentReportReason,
    pub details: Option<String>,
    pub status: ContentReportStatus,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub resolved_at: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ServiceError {
    pub code: i64,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AuthRequest {
    pub linkkeys_assertion: Option<Vec<u8>>,
    pub linkkeys_exchange_code: Option<String>,
    pub bootstrap_token: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SessionInfo {
    pub account_id: AccountId,
    pub handle: Handle,
    pub display_name: Option<String>,
    pub role: Role,
    /// default: false
    pub can_admin: bool,
    pub can_edit_library: Option<bool>,
    pub token: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeleteAccountRequest {
    pub confirmation_handle: Handle,
}

/// Library variants
#[derive(Debug, Clone, PartialEq)]
pub enum Library {
    Music,
    Audiobook,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub id: TrackId,
    pub library: Library,
    pub title: String,
    pub artist_id: Option<ArtistId>,
    pub artist_name: Option<String>,
    pub album_id: Option<AlbumId>,
    pub album_title: Option<String>,
    pub track_no: Option<u64>,
    pub disc_no: Option<u64>,
    pub duration_ms: u64,
    pub codec: Codec,
    pub bitrate_kbps: Option<u64>,
    pub sample_rate: u64,
    pub channels: u64,
    pub bit_depth: Option<u64>,
    pub root_relative_path: String,
    pub content_hash: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Album {
    pub id: AlbumId,
    pub title: String,
    pub artist_id: Option<ArtistId>,
    pub artist_name: Option<String>,
    pub year: Option<u64>,
    /// default: false
    pub has_cover_art: bool,
    pub track_count: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Artist {
    pub id: ArtistId,
    pub name: String,
    pub album_count: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Playlist {
    pub id: PlaylistId,
    pub name: String,
    pub owner: Option<AccountId>,
    pub entry_count: u64,
    pub root_relative_path: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BrowseRequest {
    /// default: "music"
    pub library: Option<Library>,
    /// default: 0
    pub offset: Option<u64>,
    /// default: 100
    pub limit: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LibraryInfo {
    pub kind: Library,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LibrariesResponse {
    pub libraries: Vec<LibraryInfo>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AlbumsResponse {
    pub albums: Vec<Album>,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArtistsResponse {
    pub artists: Vec<Artist>,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MusicFolder {
    pub path: String,
    pub release_heading: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MusicFolders {
    pub folders: Vec<MusicFolder>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MusicFolderDetail {
    pub albums: Vec<Album>,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AlbumRequest {
    pub album_id: AlbumId,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AlbumDetail {
    pub album: Album,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArtistRequest {
    pub artist_id: ArtistId,
    /// default: "music"
    pub library: Option<Library>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArtistDetail {
    pub artist: Artist,
    pub albums: Vec<Album>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SearchRequest {
    /// constraint: size in 1..=256
    pub query: String,
    /// default: "music"
    pub library: Option<Library>,
    /// default: 50
    pub limit: Option<u64>,
}

impl SearchRequest {
    /// Validate this value against the constraints declared in the CSIL spec.
    pub fn validate(&self) -> Result<(), ValidationError> {
        {
            let v = &self.query;
            if v.is_empty() || v.len() > 256usize {
                return Err(ValidationError {
                    field: "query".to_string(),
                    message: "length must be in 1..=256".to_string(),
                });
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SearchResponse {
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TransferChunk {
    pub index: u64,
    pub offset: u64,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TransferFile {
    pub root_relative_path: String,
    pub content_type: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub chunks: Vec<TransferChunk>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExportManifestRequest {
    pub track_id: TrackId,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExportManifest {
    pub track: Track,
    pub files: Vec<TransferFile>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExportChunkRequest {
    pub track_id: TrackId,
    pub root_relative_path: String,
    pub chunk_index: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExportChunk {
    pub root_relative_path: String,
    pub chunk_index: u64,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudiobookProgress {
    pub track_id: TrackId,
    pub position_ms: u64,
    /// default: false
    pub completed: bool,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudiobookProgressRequest {
    pub track_ids: Vec<TrackId>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudiobookProgressResponse {
    pub progress: Vec<AudiobookProgress>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UpdateAudiobookProgressRequest {
    pub track_id: TrackId,
    pub position_ms: u64,
    /// default: false
    pub completed: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlaylistsResponse {
    pub playlists: Vec<Playlist>,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlaylistRequest {
    pub playlist_id: PlaylistId,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeletePlaylistRequest {
    pub playlist_id: PlaylistId,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlaylistDetail {
    pub playlist: Playlist,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlockAccountRequest {
    pub account_id: AccountId,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlockedAccount {
    pub account_id: AccountId,
    pub handle: Handle,
    pub display_name: Option<String>,
    pub blocked_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlockedAccountsResponse {
    pub accounts: Vec<BlockedAccount>,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CoverArtRequest {
    pub album_id: AlbumId,
    pub max_size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CoverArt {
    pub content_type: String,
    pub data: Vec<u8>,
}

/// ArtworkKind variants
#[derive(Debug, Clone, PartialEq)]
pub enum ArtworkKind {
    Album,
    Artist,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArtworkRequest {
    pub kind: ArtworkKind,
    pub id: String,
    pub max_size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SetArtworkRequest {
    pub kind: ArtworkKind,
    pub id: String,
    pub data: Option<Vec<u8>>,
    pub candidate_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArtworkCandidatesRequest {
    pub kind: ArtworkKind,
    pub id: String,
    pub offset: Option<u64>,
    pub limit: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArtworkCandidateRequest {
    pub kind: ArtworkKind,
    pub id: String,
    pub candidate_id: String,
    pub max_size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArtworkCandidate {
    pub id: String,
    pub label: String,
    pub width: u64,
    pub height: u64,
    pub role: String,
    pub suggested: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArtworkCandidates {
    pub candidates: Vec<ArtworkCandidate>,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReportContentRequest {
    pub target_type: ContentReportTargetType,
    pub target_id: String,
    pub reason: ContentReportReason,
    pub details: Option<String>,
}

/// PlayerKind variants
#[derive(Debug, Clone, PartialEq)]
pub enum PlayerKind {
    Shared,
    Private,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Player {
    pub id: PlayerId,
    pub kind: PlayerKind,
    pub name: String,
    pub node_id: Option<NodeId>,
    pub device_id: Option<DeviceId>,
    pub owner: Option<AccountId>,
    /// default: false
    pub audio_blocked: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QueueItem {
    pub queue_item_id: u64,
    pub track_id: TrackId,
    pub library: Option<Library>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerState {
    pub player_id: PlayerId,
    pub revision: u64,
    pub status: PlayerStatus,
    pub current_index: Option<u64>,
    pub playback_id: Option<String>,
    pub position_ms: Option<u64>,
    /// constraint: <= 100
    /// default: 100
    pub volume: u64,
    pub repeat_mode: RepeatMode,
    /// default: false
    pub shuffle: bool,
    pub error: Option<String>,
    /// default: false
    pub can_undo: bool,
    pub queue: Vec<QueueItem>,
}

impl PlayerState {
    /// Validate this value against the constraints declared in the CSIL spec.
    pub fn validate(&self) -> Result<(), ValidationError> {
        {
            let v = &self.volume;
            if *v > 100 {
                return Err(ValidationError {
                    field: "volume".to_string(),
                    message: "is above maximum".to_string(),
                });
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListPlayersRequest {
    pub kind: Option<PlayerKind>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListPlayersResponse {
    pub players: Vec<Player>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SubscribeRequest {
    pub player_id: PlayerId,
    /// default: true
    pub active: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdEnqueue {
    pub op: String,
    pub track_ids: Vec<TrackId>,
    pub at_index: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdEnqueueNext {
    pub op: String,
    pub track_ids: Vec<TrackId>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdRemove {
    pub op: String,
    pub index: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdRemoveItem {
    pub op: String,
    pub queue_item_id: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdReorder {
    pub op: String,
    pub from_index: u64,
    pub to_index: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdMoveItem {
    pub op: String,
    pub queue_item_id: u64,
    pub before_queue_item_id: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdClear {
    pub op: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdPlay {
    pub op: String,
    pub index: Option<u64>,
    pub queue_item_id: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdReplaceAndPlay {
    pub op: String,
    pub track_ids: Vec<TrackId>,
    /// default: 0
    pub start_index: Option<u64>,
    /// default: 0
    pub position_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdPause {
    pub op: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdNext {
    pub op: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdPrevious {
    pub op: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdSeek {
    pub op: String,
    pub position_ms: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdVolume {
    pub op: String,
    /// constraint: <= 100
    pub volume: u64,
}

impl CmdVolume {
    /// Validate this value against the constraints declared in the CSIL spec.
    pub fn validate(&self) -> Result<(), ValidationError> {
        {
            let v = &self.volume;
            if *v > 100 {
                return Err(ValidationError {
                    field: "volume".to_string(),
                    message: "is above maximum".to_string(),
                });
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdSetRepeat {
    pub op: String,
    pub repeat_mode: RepeatMode,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdSetShuffle {
    pub op: String,
    pub shuffle: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdUndo {
    pub op: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdPlaybackCompleted {
    pub op: String,
    pub playback_id: String,
    pub queue_item_id: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdPlaybackFailed {
    pub op: String,
    pub playback_id: String,
    pub queue_item_id: u64,
    /// constraint: size in 1..=1024
    pub error: String,
}

impl CmdPlaybackFailed {
    /// Validate this value against the constraints declared in the CSIL spec.
    pub fn validate(&self) -> Result<(), ValidationError> {
        {
            let v = &self.error;
            if v.is_empty() || v.len() > 1024usize {
                return Err(ValidationError {
                    field: "error".to_string(),
                    message: "length must be in 1..=1024".to_string(),
                });
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CmdPlaybackState {
    pub op: String,
    pub playback_id: String,
    pub queue_item_id: u64,
    pub status: PlayerStatus,
    pub position_ms: u64,
}

/// PlayerCommand variants
#[derive(Debug, Clone, PartialEq)]
pub enum PlayerCommand {
    Variant0(CmdEnqueue),
    Variant1(CmdEnqueueNext),
    Variant2(CmdRemove),
    Variant3(CmdRemoveItem),
    Variant4(CmdReorder),
    Variant5(CmdMoveItem),
    Variant6(CmdClear),
    Variant7(CmdPlay),
    Variant8(CmdReplaceAndPlay),
    Variant9(CmdPause),
    Variant10(CmdNext),
    Variant11(CmdPrevious),
    Variant12(CmdSeek),
    Variant13(CmdVolume),
    Variant14(CmdSetRepeat),
    Variant15(CmdSetShuffle),
    Variant16(CmdUndo),
    Variant17(CmdPlaybackCompleted),
    Variant18(CmdPlaybackFailed),
    Variant19(CmdPlaybackState),
}

#[derive(Debug, Clone, PartialEq)]
pub struct CommandRequest {
    pub player_id: PlayerId,
    pub command: PlayerCommand,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnableShareRequest {
    /// constraint: size in 1..=48
    /// default: "Device"
    pub suffix: Option<String>,
}

impl EnableShareRequest {
    /// Validate this value against the constraints declared in the CSIL spec.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if let Some(v) = &self.suffix {
            if v.is_empty() || v.len() > 48usize {
                return Err(ValidationError {
                    field: "suffix".to_string(),
                    message: "length must be in 1..=48".to_string(),
                });
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DisableShareRequest {
    pub player_id: PlayerId,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShareResult {
    pub player: Player,
}

/// ShareAccess variants
#[derive(Debug, Clone, PartialEq)]
pub enum ShareAccess {
    Everyone,
    Selected,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShareAccessRequest {
    pub player_id: PlayerId,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShareCandidate {
    pub account_id: AccountId,
    pub handle: String,
    pub display_name: Option<String>,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShareAccessInfo {
    pub player_id: PlayerId,
    pub access: ShareAccess,
    pub accounts: Vec<ShareCandidate>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SetShareAccessRequest {
    pub player_id: PlayerId,
    pub access: ShareAccess,
    pub account_ids: Vec<AccountId>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaOpen {
    pub kind: String,
    pub stream_id: String,
    pub track_id: TrackId,
    pub pref: StreamPref,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaSeek {
    pub kind: String,
    pub stream_id: String,
    pub position_ms: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaPause {
    pub kind: String,
    pub stream_id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaResume {
    pub kind: String,
    pub stream_id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaStop {
    pub kind: String,
    pub stream_id: String,
}

/// MediaControl variants
#[derive(Debug, Clone, PartialEq)]
pub enum MediaControl {
    Variant0(MediaOpen),
    Variant1(MediaSeek),
    Variant2(MediaPause),
    Variant3(MediaResume),
    Variant4(MediaStop),
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaHeader {
    pub kind: String,
    pub stream_id: String,
    pub codec: Codec,
    pub transcoded: bool,
    pub sample_rate: u64,
    pub channels: u64,
    pub duration_ms: Option<u64>,
    /// default: 0
    pub trim_start_samples: u64,
    /// default: 0
    pub trim_end_samples: u64,
    pub codec_config: Option<Vec<u8>>,
}

/// MediaEndReason variants
#[derive(Debug, Clone, PartialEq)]
pub enum MediaEndReason {
    Eos,
    Stopped,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaChunk {
    pub kind: String,
    pub stream_id: String,
    pub seq: u64,
    pub timestamp_ms: Option<u64>,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaEnd {
    pub kind: String,
    pub stream_id: String,
    pub reason: Option<MediaEndReason>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaFail {
    pub kind: String,
    pub stream_id: String,
    pub error: ServiceError,
}

/// MediaEvent variants
#[derive(Debug, Clone, PartialEq)]
pub enum MediaEvent {
    Variant0(MediaHeader),
    Variant1(MediaChunk),
    Variant2(MediaEnd),
    Variant3(MediaFail),
}

#[derive(Debug, Clone, PartialEq)]
pub struct AudioOutput {
    pub os_device_id: DeviceId,
    pub friendly_name: Option<String>,
    pub channels: u64,
    pub sample_rates: Vec<u64>,
    /// default: false
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RegisterNodeRequest {
    pub hostname: String,
    pub platform: String,
    pub arch: String,
    pub outputs: Vec<AudioOutput>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RegisterNodeResponse {
    pub node_id: NodeId,
    pub players: Vec<Player>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DirLoad {
    pub op: String,
    pub player_id: PlayerId,
    pub queue_item_id: u64,
    pub playback_id: String,
    pub track_id: TrackId,
    pub pref: StreamPref,
    pub position_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DirPause {
    pub op: String,
    pub player_id: PlayerId,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DirResume {
    pub op: String,
    pub player_id: PlayerId,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DirStop {
    pub op: String,
    pub player_id: PlayerId,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DirVolume {
    pub op: String,
    pub player_id: PlayerId,
    /// constraint: <= 100
    pub volume: u64,
}

impl DirVolume {
    /// Validate this value against the constraints declared in the CSIL spec.
    pub fn validate(&self) -> Result<(), ValidationError> {
        {
            let v = &self.volume;
            if *v > 100 {
                return Err(ValidationError {
                    field: "volume".to_string(),
                    message: "is above maximum".to_string(),
                });
            }
        }
        Ok(())
    }
}

/// NodeDirective variants
#[derive(Debug, Clone, PartialEq)]
pub enum NodeDirective {
    Variant0(DirLoad),
    Variant1(DirPause),
    Variant2(DirResume),
    Variant3(DirStop),
    Variant4(DirVolume),
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodeReport {
    pub player_id: PlayerId,
    /// default: "state"
    pub event: Option<NodeEvent>,
    pub status: PlayerStatus,
    pub queue_item_id: Option<u64>,
    pub playback_id: Option<String>,
    pub position_ms: Option<u64>,
    /// constraint: size in 1..=1024
    pub error: Option<String>,
    /// default: false
    pub audio_blocked: Option<bool>,
}

impl NodeReport {
    /// Validate this value against the constraints declared in the CSIL spec.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if let Some(v) = &self.error {
            if v.is_empty() || v.len() > 1024usize {
                return Err(ValidationError {
                    field: "error".to_string(),
                    message: "length must be in 1..=1024".to_string(),
                });
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub id: AccountId,
    pub handle: Handle,
    pub display_name: Option<String>,
    pub role: Role,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub can_edit_library: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListAccountsResponse {
    pub accounts: Vec<Account>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SetLibraryEditorRequest {
    pub account_id: AccountId,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SetRoleRequest {
    pub account_id: AccountId,
    pub role: Role,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AdminDeleteAccountRequest {
    pub account_id: AccountId,
    pub confirmation_handle: Handle,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrustDomainRequest {
    pub domain: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrustedDomains {
    pub domains: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrustedIdentity {
    pub domain: String,
    pub handle: Option<String>,
    pub source: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrustedIdentities {
    pub identities: Vec<TrustedIdentity>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrustIdentityRequest {
    pub identity: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RevokeTrustedIdentityRequest {
    pub identity: String,
}

/// NodeKind variants
#[derive(Debug, Clone, PartialEq)]
pub enum NodeKind {
    Core,
    Satellite,
    Client,
}

/// AudioOutputsState variants
#[derive(Debug, Clone, PartialEq)]
pub enum AudioOutputsState {
    None,
    Some,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeviceInfo {
    pub id: DeviceId,
    pub os_device_id: String,
    pub friendly_name: String,
    /// default: false
    pub is_default: bool,
    /// default: true
    pub enabled: bool,
    pub group_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodeInfo {
    pub id: NodeId,
    pub kind: NodeKind,
    pub hostname: String,
    pub friendly_name: String,
    pub platform: String,
    pub arch: String,
    pub last_seen: Option<chrono::DateTime<chrono::Utc>>,
    pub audio_outputs: AudioOutputsState,
    pub devices: Vec<DeviceInfo>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListNodesResponse {
    pub nodes: Vec<NodeInfo>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RenameNodeRequest {
    pub node_id: NodeId,
    /// constraint: size in 1..=64
    pub friendly_name: String,
}

impl RenameNodeRequest {
    /// Validate this value against the constraints declared in the CSIL spec.
    pub fn validate(&self) -> Result<(), ValidationError> {
        {
            let v = &self.friendly_name;
            if v.is_empty() || v.len() > 64usize {
                return Err(ValidationError {
                    field: "friendly_name".to_string(),
                    message: "length must be in 1..=64".to_string(),
                });
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RenameDeviceRequest {
    pub device_id: DeviceId,
    /// constraint: size in 1..=64
    pub friendly_name: String,
}

impl RenameDeviceRequest {
    /// Validate this value against the constraints declared in the CSIL spec.
    pub fn validate(&self) -> Result<(), ValidationError> {
        {
            let v = &self.friendly_name;
            if v.is_empty() || v.len() > 64usize {
                return Err(ValidationError {
                    field: "friendly_name".to_string(),
                    message: "length must be in 1..=64".to_string(),
                });
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SetDeviceAccessRequest {
    pub device_id: DeviceId,
    pub enabled: bool,
    pub group_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GroupInfo {
    pub id: String,
    pub name: String,
    pub member_account_ids: Vec<AccountId>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListGroupsResponse {
    pub groups: Vec<GroupInfo>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreateGroupRequest {
    /// constraint: size in 1..=64
    pub name: String,
}

impl CreateGroupRequest {
    /// Validate this value against the constraints declared in the CSIL spec.
    pub fn validate(&self) -> Result<(), ValidationError> {
        {
            let v = &self.name;
            if v.is_empty() || v.len() > 64usize {
                return Err(ValidationError {
                    field: "name".to_string(),
                    message: "length must be in 1..=64".to_string(),
                });
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SetGroupMembersRequest {
    pub group_id: String,
    pub member_account_ids: Vec<AccountId>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DeleteGroupRequest {
    pub group_id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SatelliteTokenInfo {
    pub id: String,
    pub name: String,
    /// default: true
    pub default_enabled: bool,
    pub default_group_ids: Vec<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListSatelliteTokensResponse {
    pub satellites: Vec<SatelliteTokenInfo>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CreateNodeTokenRequest {
    pub label: Option<String>,
    /// default: true
    pub default_enabled: bool,
    pub default_group_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodeTokenResult {
    pub token: String,
    pub fingerprints: Vec<String>,
    pub satellite: SatelliteTokenInfo,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RevokeSatelliteTokenRequest {
    pub satellite_id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportTrackRequest {
    /// default: "music"
    pub library: Option<Library>,
    pub root_relative_path: String,
    pub content_type: String,
    pub content_hash: Option<String>,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportResult {
    pub imported: bool,
    pub track_id: Option<TrackId>,
    pub track: Option<Track>,
    /// default: false
    pub skipped_existing: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MissingChunk {
    pub file_index: u64,
    pub chunk_index: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BeginImportRequest {
    /// default: "music"
    pub library: Option<Library>,
    pub track_file_index: u64,
    pub files: Vec<TransferFile>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BeginImportResult {
    pub transfer_id: String,
    pub missing_chunks: Vec<MissingChunk>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportChunkRequest {
    pub transfer_id: String,
    pub file_index: u64,
    pub chunk_index: u64,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FinishImportRequest {
    pub transfer_id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CancelImportRequest {
    pub transfer_id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub entries: std::collections::HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SetSettingRequest {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LibraryResyncStatus {
    pub running: bool,
    /// default: false
    pub started: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListContentReportsResponse {
    pub reports: Vec<ContentReport>,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UpdateContentReportStatusRequest {
    pub report_id: ContentReportId,
    pub status: ContentReportStatus,
}

/// ChangeTopic variants
#[derive(Debug, Clone, PartialEq)]
pub enum ChangeTopic {
    Players,
    Libraries,
    Playlists,
    Progress,
    Session,
    Accounts,
    Trust,
    Nodes,
    Groups,
    Settings,
    Imports,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WatchChangesRequest {
    /// default: true
    pub active: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DataChange {
    pub topic: ChangeTopic,
    pub revision: u64,
}
