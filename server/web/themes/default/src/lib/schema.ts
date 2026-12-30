// TypeScript mirror of the CSIL records in `schema/*.csil`. Hand-written to stay
// readable; kept in lockstep with the schema (the source of truth). Optional CSIL
// fields (`?`) are optional here; `.default` values are applied by the server, so
// we treat them as optional on read and omit them on write unless set.
//
// These are plain data shapes. The wire codec (`csil.ts`) turns them into the
// canonical CBOR maps `codec.gen.rs` expects — keyed by these exact field names.

// --- common.csil ---------------------------------------------------------

export type Role = "admin" | "member" | "guest";
export type PlayerStatus = "stopped" | "playing" | "paused";
export type RepeatMode = "off" | "all" | "one";
export type NodeEvent = "ready" | "state" | "completed" | "failed";
export type Codec = "mp3" | "aac" | "vorbis" | "flac" | "alac" | "opus" | "wav";
export type TranscodeCodec = "aac" | "mp3";

export interface StreamPref {
  max_bitrate_kbps?: number;
  prefer_original?: boolean;
  transcode_codec?: TranscodeCodec;
}

export interface Page {
  offset?: number;
  limit?: number;
}

export interface Ok {
  ok: boolean;
}

export interface ServiceError {
  code: number;
  message: string;
}

export type ContentReportTargetType = "playlist" | "account";
export type ContentReportReason = "objectionable-content" | "harassment" | "spam" | "other";
export type ContentReportStatus = "open" | "resolved" | "dismissed";

export interface ContentReport {
  id: string;
  reporter_account_id: string;
  target_type: ContentReportTargetType;
  target_id: string;
  reason: ContentReportReason;
  details?: string;
  status: ContentReportStatus;
  created_at: Date;
  resolved_at?: Date;
}

// --- session.csil --------------------------------------------------------

export interface AuthRequest {
  linkkeys_assertion?: Uint8Array;
  linkkeys_exchange_code?: string;
  bootstrap_token?: string;
}

export interface SessionInfo {
  can_edit_library?: boolean;
  account_id: string;
  handle: string;
  display_name?: string;
  role: Role;
  can_admin?: boolean;
  /** Minted session token, returned once on `authenticate`. */
  token?: string;
}

export interface DeleteAccountRequest {
  confirmation_handle: string;
}

// --- library.csil --------------------------------------------------------

export interface MusicFolder { path: string; release_heading: boolean }
export interface MusicFolderDetail { albums: Album[]; tracks: Track[] }

export type Library = "music" | "audiobook";

export interface Track {
  id: string;
  library: Library;
  title: string;
  artist_id?: string;
  artist_name?: string;
  album_id?: string;
  album_title?: string;
  track_no?: number;
  disc_no?: number;
  duration_ms: number;
  codec: Codec;
  bitrate_kbps?: number;
  sample_rate: number;
  channels: number;
  bit_depth?: number;
  root_relative_path: string;
  content_hash?: string;
}

export interface Album {
  id: string;
  title: string;
  artist_id?: string;
  artist_name?: string;
  year?: number;
  has_cover_art?: boolean;
  track_count: number;
}

export interface Artist {
  id: string;
  name: string;
  album_count: number;
}

export interface Playlist {
  id: string;
  name: string;
  owner?: string;
  entry_count: number;
  root_relative_path: string;
}

export interface BlockAccountRequest {
  account_id: string;
}

export interface BlockedAccount {
  account_id: string;
  handle: string;
  display_name?: string;
  blocked_at: Date;
}

export interface BlockedAccountsResponse {
  accounts: BlockedAccount[];
  total: number;
}

export interface BrowseRequest {
  library?: Library;
  offset?: number;
  limit?: number;
}

export interface LibraryInfo {
  kind: Library;
}

export interface LibrariesResponse {
  libraries: LibraryInfo[];
}

export interface AlbumsResponse {
  albums: Album[];
  total: number;
}
export interface ArtistsResponse {
  artists: Artist[];
  total: number;
}
export interface AlbumRequest {
  album_id: string;
}
export interface AlbumDetail {
  album: Album;
  tracks: Track[];
}
export interface ArtistRequest {
  artist_id: string;
  library?: Library;
}
export interface ArtistDetail {
  artist: Artist;
  albums: Album[];
}
export interface SearchRequest {
  query: string;
  library?: Library;
  limit?: number;
}
export interface SearchResponse {
  artists: Artist[];
  albums: Album[];
  tracks: Track[];
}
export interface TransferChunk {
  index: number;
  offset: number;
  size: number;
  sha256: string;
}
export interface TransferFile {
  root_relative_path: string;
  content_type: string;
  size_bytes: number;
  sha256: string;
  chunks: TransferChunk[];
}
export interface ExportManifestRequest { track_id: string }
export interface ExportManifest { track: Track; files: TransferFile[] }
export interface ExportChunkRequest {
  track_id: string;
  root_relative_path: string;
  chunk_index: number;
}
export interface ExportChunk {
  root_relative_path: string;
  chunk_index: number;
  data: Uint8Array;
}

export interface AudiobookProgress {
  track_id: string;
  position_ms: number;
  completed: boolean;
  updated_at: Date;
}

export interface AudiobookProgressRequest {
  track_ids: string[];
}

export interface AudiobookProgressResponse {
  progress: AudiobookProgress[];
}

export interface UpdateAudiobookProgressRequest {
  track_id: string;
  position_ms: number;
  completed: boolean;
}
export interface PlaylistsResponse {
  playlists: Playlist[];
  total: number;
}
export interface PlaylistRequest {
  playlist_id: string;
}
export interface PlaylistDetail {
  playlist: Playlist;
  tracks: Track[];
}
export interface DeletePlaylistRequest {
  playlist_id: string;
}
export interface ReportContentRequest {
  target_type: ContentReportTargetType;
  target_id: string;
  reason: ContentReportReason;
  details?: string;
}
export type ArtworkKind = "album" | "artist";
export interface ArtworkRequest { kind: ArtworkKind; id: string; max_size?: number }
export interface SetArtworkRequest { kind: ArtworkKind; id: string; data?: Uint8Array; candidate_id?: string }
export interface ArtworkCandidate { id: string; label: string; width: number; height: number; role: string; suggested: boolean }
export interface ArtworkCandidates { candidates: ArtworkCandidate[]; total: number }
export interface CoverArtRequest {
  album_id: string;
  max_size?: number;
}
export interface CoverArt {
  content_type: string;
  data: Uint8Array;
}

// --- player.csil ---------------------------------------------------------

export type PlayerKind = "shared" | "private";

export interface Player {
  id: string;
  kind: PlayerKind;
  name: string;
  node_id?: string;
  device_id?: string;
  owner?: string;
  /** Reachable, but silent until somebody acts at the device itself. */
  audio_blocked?: boolean;
}

export interface QueueItem {
  queue_item_id: number;
  track_id: string;
  library?: Library;
  title?: string;
  artist?: string;
  duration_ms?: number;
}

export interface PlayerState {
  player_id: string;
  revision: number;
  status: PlayerStatus;
  current_index?: number;
  playback_id?: string;
  position_ms?: number;
  volume: number;
  repeat_mode: RepeatMode;
  shuffle: boolean;
  error?: string;
  can_undo: boolean;
  queue: QueueItem[];
}

export interface ListPlayersRequest {
  kind?: PlayerKind;
}
export interface ListPlayersResponse {
  players: Player[];
}
export interface SubscribeRequest {
  player_id: string;
  active?: boolean;
}

// --- changes.csil --------------------------------------------------------

export type ChangeTopic =
  | "players"
  | "libraries"
  | "playlists"
  | "progress"
  | "session"
  | "accounts"
  | "trust"
  | "nodes"
  | "groups"
  | "settings"
  | "imports";

export interface WatchChangesRequest {
  active?: boolean;
}

export interface DataChange {
  topic: ChangeTopic;
  revision: number;
}

// Transport/queue commands, discriminated on `op`.
export type PlayerCommand =
  | { op: "enqueue"; track_ids: string[]; at_index?: number }
  | { op: "enqueue-next"; track_ids: string[] }
  | { op: "remove"; index: number }
  | { op: "remove-item"; queue_item_id: number }
  | { op: "reorder"; from_index: number; to_index: number }
  | { op: "move-item"; queue_item_id: number; before_queue_item_id?: number }
  | { op: "clear" }
  | { op: "play"; index?: number; queue_item_id?: number }
  | { op: "replace-and-play"; track_ids: string[]; start_index?: number; position_ms?: number }
  | { op: "pause" }
  | { op: "next" }
  | { op: "previous" }
  | { op: "seek"; position_ms: number }
  | { op: "volume"; volume: number }
  | { op: "set-repeat"; repeat_mode: RepeatMode }
  | { op: "set-shuffle"; shuffle: boolean }
  | { op: "undo" }
  | { op: "playback-completed"; playback_id: string; queue_item_id: number }
  | { op: "playback-failed"; playback_id: string; queue_item_id: number; error: string }
  | { op: "playback-state"; playback_id: string; queue_item_id: number; status: PlayerStatus; position_ms: number };

export interface CommandRequest {
  player_id: string;
  command: PlayerCommand;
}

export interface EnableShareRequest {
  suffix?: string;
}
export interface DisableShareRequest {
  player_id: string;
}
export interface ShareResult {
  player: Player;
}
/** `everyone`: every signed-in account. `selected`: the owner and the listed accounts. */
export type ShareAccess = "everyone" | "selected";
export interface ShareAccessRequest {
  player_id: string;
}
export interface ShareCandidate {
  account_id: string;
  handle: string;
  display_name?: string;
  selected: boolean;
}
export interface ShareAccessInfo {
  player_id: string;
  access: ShareAccess;
  accounts: ShareCandidate[];
}
export interface SetShareAccessRequest {
  player_id: string;
  access: ShareAccess;
  account_ids: string[];
}

// --- media.csil ----------------------------------------------------------

// Client -> server control, discriminated on `kind`.
export type MediaControl =
  | { kind: "open"; stream_id: string; track_id: string; pref: StreamPref }
  | { kind: "seek"; stream_id: string; position_ms: number }
  | { kind: "pause"; stream_id: string }
  | { kind: "resume"; stream_id: string }
  | { kind: "stop"; stream_id: string };

export type MediaEndReason = "eos" | "stopped";

export interface MediaHeader {
  kind: "header";
  stream_id: string;
  codec: Codec;
  transcoded: boolean;
  sample_rate: number;
  channels: number;
  duration_ms?: number;
  trim_start_samples?: number;
  trim_end_samples?: number;
  codec_config?: Uint8Array;
}
export interface MediaChunk {
  kind: "chunk";
  stream_id: string;
  seq: number;
  timestamp_ms?: number;
  data: Uint8Array;
}
export interface MediaEnd {
  kind: "end";
  stream_id: string;
  reason?: MediaEndReason;
}
export interface MediaFail {
  kind: "error";
  stream_id: string;
  error: ServiceError;
}
export type MediaEvent = MediaHeader | MediaChunk | MediaEnd | MediaFail;

// --- node.csil (admin/jukebox surface types reused in the UI) ------------

export interface AudioOutput {
  os_device_id: string;
  friendly_name?: string;
  channels: number;
  sample_rates: number[];
  is_default?: boolean;
}
export interface RegisterNodeRequest {
  hostname: string;
  platform: string;
  arch: string;
  outputs: AudioOutput[];
}
export interface RegisterNodeResponse {
  node_id: string;
  players: Player[];
}
export interface NodeReport {
  player_id: string;
  event?: NodeEvent;
  status: PlayerStatus;
  queue_item_id?: number;
  playback_id?: string;
  position_ms?: number;
  error?: string;
  audio_blocked?: boolean;
}

// --- admin.csil ----------------------------------------------------------

export interface Account {
  can_edit_library?: boolean;
  id: string;
  handle: string;
  display_name?: string;
  role: Role;
  created_at: Date;
}
export interface ListAccountsResponse {
  accounts: Account[];
}
export interface SetRoleRequest {
  account_id: string;
  role: Role;
}
export interface AdminDeleteAccountRequest {
  account_id: string;
  confirmation_handle: string;
}
export interface ListContentReportsResponse {
  reports: ContentReport[];
  total: number;
}
export interface UpdateContentReportStatusRequest {
  report_id: string;
  status: ContentReportStatus;
}
export interface TrustDomainRequest {
  domain: string;
}
export interface TrustedDomains {
  domains: string[];
}
export interface TrustedIdentity {
  domain: string;
  handle?: string;
  source: string;
  created_at: Date;
}
export interface TrustedIdentities {
  identities: TrustedIdentity[];
}
export interface TrustIdentityRequest {
  identity: string;
}
export interface RevokeTrustedIdentityRequest {
  identity: string;
}

export type NodeKind = "core" | "satellite" | "client";
export type AudioOutputsState = "none" | "some";

export interface DeviceInfo {
  id: string;
  os_device_id: string;
  friendly_name: string;
  is_default?: boolean;
  enabled?: boolean;
  group_ids: string[];
}
export interface NodeInfo {
  id: string;
  kind: NodeKind;
  hostname: string;
  friendly_name: string;
  platform: string;
  arch: string;
  last_seen?: Date;
  audio_outputs: AudioOutputsState;
  devices: DeviceInfo[];
}
export interface ListNodesResponse {
  nodes: NodeInfo[];
}
export interface RenameNodeRequest {
  node_id: string;
  friendly_name: string;
}
export interface RenameDeviceRequest {
  device_id: string;
  friendly_name: string;
}
export interface CreateNodeTokenRequest {
  label?: string;
  default_enabled?: boolean;
  default_group_ids: string[];
}
export interface NodeTokenResult {
  token: string;
  fingerprints: string[];
  satellite: SatelliteTokenInfo;
}
export interface SetDeviceAccessRequest {
  device_id: string;
  enabled: boolean;
  group_ids: string[];
}
export interface GroupInfo {
  id: string;
  name: string;
  member_account_ids: string[];
}
export interface ListGroupsResponse { groups: GroupInfo[] }
export interface SatelliteTokenInfo {
  id: string;
  name: string;
  default_enabled?: boolean;
  default_group_ids: string[];
  created_at: Date;
}
export interface ListSatelliteTokensResponse { satellites: SatelliteTokenInfo[] }
export interface ImportTrackRequest {
  library?: Library;
  root_relative_path: string;
  content_type: string;
  content_hash?: string;
  data: Uint8Array;
}
export interface ImportResult {
  imported: boolean;
  track_id?: string;
  track?: Track;
  skipped_existing?: boolean;
}
export interface MissingChunk { file_index: number; chunk_index: number }
export interface BeginImportRequest {
  library?: Library;
  track_file_index: number;
  files: TransferFile[];
}
export interface BeginImportResult {
  transfer_id: string;
  missing_chunks: MissingChunk[];
}
export interface ImportChunkRequest {
  transfer_id: string;
  file_index: number;
  chunk_index: number;
  data: Uint8Array;
}
export interface FinishImportRequest { transfer_id: string }
export interface CancelImportRequest { transfer_id: string }
export interface Settings {
  entries: Record<string, string>;
}
export interface SetSettingRequest {
  key: string;
  value: string;
}
export interface LibraryResyncStatus {
  running: boolean;
  started?: boolean;
}
