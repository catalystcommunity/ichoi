// Typed service clients over a `CsilConnection`. One method per CSIL operation in
// `schema/*.csil`. Request records are encoded to canonical CBOR and decoded on
// the way back; the connection handles correlation and the ServiceError arm.
//
// Every CSIL record is, on the wire, a canonical-CBOR map keyed by its field
// names. Our CBOR codec maps a plain JS object to exactly that, so we do not need
// a hand-written codec per type — `encodeRecord`/`decodeRecord` cover them all.

import { decode as cborDecode, encode as cborEncode } from "./cbor.ts";
import type { CborValue } from "./cbor.ts";
import type { CsilConnection } from "./csil.ts";
import { playerCommandWireValue } from "./player-command-codec.ts";
import type {
  Account,
  AudiobookProgress,
  AudiobookProgressRequest,
  AudiobookProgressResponse,
  AlbumDetail,
  AlbumRequest,
  AlbumsResponse,
  ArtistDetail,
  ArtistRequest,
  ArtistsResponse,
  AuthRequest,
  BrowseRequest,
  CommandRequest,
  CoverArt,
  CoverArtRequest,
  ArtworkRequest,
  ArtworkCandidates,
  SetArtworkRequest,
  CreateNodeTokenRequest,
  ContentReport,
  DeleteAccountRequest,
  DeletePlaylistRequest,
  DataChange,
  GroupInfo,
  DeviceInfo,
  DisableShareRequest,
  EnableShareRequest,
  ExportChunk,
  ExportChunkRequest,
  ExportManifest,
  ExportManifestRequest,
  ImportResult,
  ImportChunkRequest,
  ImportTrackRequest,
  BeginImportRequest,
  BeginImportResult,
  BlockAccountRequest,
  BlockedAccountsResponse,
  FinishImportRequest,
  CancelImportRequest,
  ListAccountsResponse,
  ListContentReportsResponse,
  ListGroupsResponse,
  LibrariesResponse,
  MusicFolder,
  MusicFolderDetail,
  LibraryResyncStatus,
  ListNodesResponse,
  ListSatelliteTokensResponse,
  ListPlayersRequest,
  ListPlayersResponse,
  MediaControl,
  MediaEvent,
  NodeInfo,
  NodeReport,
  NodeTokenResult,
  Ok,
  Page,
  RegisterNodeRequest,
  RegisterNodeResponse,
  ReportContentRequest,
  PlayerState,
  PlaylistDetail,
  PlaylistRequest,
  PlaylistsResponse,
  SearchRequest,
  SearchResponse,
  SessionInfo,
  SetRoleRequest,
  SetDeviceAccessRequest,
  SetSettingRequest,
  Settings,
  SetShareAccessRequest,
  ShareAccessInfo,
  ShareAccessRequest,
  ShareResult,
  SubscribeRequest,
  TrustDomainRequest,
  TrustIdentityRequest,
  TrustedDomains,
  TrustedIdentities,
  RevokeTrustedIdentityRequest,
  UpdateAudiobookProgressRequest,
  UpdateContentReportStatusRequest,
  AdminDeleteAccountRequest,
  WatchChangesRequest,
} from "./schema.ts";

const SESSION = "SessionService";
const LIBRARY = "LibraryService";
const PLAYER = "PlayerService";
const MEDIA = "MediaService";
const ADMIN = "AdminService";
const NODE = "NodeService";
const CHANGE = "ChangeService";

function encodeRecord(obj: object): Uint8Array {
  return cborEncode(obj as CborValue);
}

function encodeCommandRequest(req: CommandRequest): Uint8Array {
  return cborEncode(playerCommandWireValue(req));
}

function decodeRecord<T>(bytes: Uint8Array): T {
  return cborDecode(bytes) as unknown as T;
}

export class SessionService {
  constructor(private readonly conn: CsilConnection) {}

  authenticate(req: AuthRequest): Promise<SessionInfo> {
    return this.conn.call(SESSION, "authenticate", encodeRecord(req), decodeRecord<SessionInfo>);
  }
  whoami(page: Page = {}): Promise<SessionInfo> {
    return this.conn.call(SESSION, "whoami", encodeRecord(page), decodeRecord<SessionInfo>);
  }
  logout(page: Page = {}): Promise<Ok> {
    return this.conn.call(SESSION, "logout", encodeRecord(page), decodeRecord<Ok>);
  }
  deleteAccount(req: DeleteAccountRequest): Promise<Ok> {
    return this.conn.call(SESSION, "delete-account", encodeRecord(req), decodeRecord<Ok>);
  }
}

export class LibraryService {
  constructor(private readonly conn: CsilConnection, private readonly artworkConnections: CsilConnection[] = [conn]) {}
  private artworkIndex = 0;
  private artworkConnection(): CsilConnection { return this.artworkConnections[this.artworkIndex++ % this.artworkConnections.length]!; }

  listLibraries(page: Page = {}): Promise<LibrariesResponse> {
    return this.conn.call(
      LIBRARY,
      "list-libraries",
      encodeRecord(page),
      decodeRecord<LibrariesResponse>,
    );
  }
  listMusicFolders(): Promise<{ folders: MusicFolder[] }> {
    return this.conn.call(LIBRARY, "list-music-folders", encodeRecord({}), decodeRecord<{ folders: MusicFolder[] }>);
  }
  getMusicFolder(folder: MusicFolder): Promise<MusicFolderDetail> {
    return this.conn.call(LIBRARY, "get-music-folder", encodeRecord(folder), decodeRecord<MusicFolderDetail>);
  }
  listAlbums(req: BrowseRequest = {}): Promise<AlbumsResponse> {
    return this.conn.call(LIBRARY, "list-albums", encodeRecord(req), decodeRecord<AlbumsResponse>);
  }
  listArtists(req: BrowseRequest = {}): Promise<ArtistsResponse> {
    return this.conn.call(LIBRARY, "list-artists", encodeRecord(req), decodeRecord<ArtistsResponse>);
  }
  getAlbum(req: AlbumRequest): Promise<AlbumDetail> {
    return this.conn.call(LIBRARY, "get-album", encodeRecord(req), decodeRecord<AlbumDetail>);
  }
  getArtist(req: ArtistRequest): Promise<ArtistDetail> {
    return this.conn.call(LIBRARY, "get-artist", encodeRecord(req), decodeRecord<ArtistDetail>);
  }
  search(req: SearchRequest): Promise<SearchResponse> {
    return this.conn.call(LIBRARY, "search", encodeRecord(req), decodeRecord<SearchResponse>);
  }
  exportManifest(req: ExportManifestRequest): Promise<ExportManifest> {
    return this.conn.call(
      LIBRARY,
      "export-manifest",
      encodeRecord(req),
      decodeRecord<ExportManifest>,
      300_000,
    );
  }
  exportChunk(req: ExportChunkRequest): Promise<ExportChunk> {
    return this.conn.call(
      LIBRARY,
      "export-chunk",
      encodeRecord(req),
      decodeRecord<ExportChunk>,
      120_000,
    );
  }
  listPlaylists(req: BrowseRequest = {}): Promise<PlaylistsResponse> {
    return this.conn.call(
      LIBRARY,
      "list-playlists",
      encodeRecord(req),
      decodeRecord<PlaylistsResponse>,
    );
  }
  /** Loads every page of visible playlists. */
  async listAllPlaylists(): Promise<PlaylistsResponse> {
    const playlists: PlaylistsResponse["playlists"] = [];
    for (;;) {
      const page = await this.listPlaylists({ offset: playlists.length, limit: 1000 });
      playlists.push(...page.playlists);
      if (page.playlists.length === 0 || playlists.length >= page.total) {
        return { playlists, total: page.total };
      }
    }
  }
  getPlaylist(req: PlaylistRequest): Promise<PlaylistDetail> {
    return this.conn.call(LIBRARY, "get-playlist", encodeRecord(req), decodeRecord<PlaylistDetail>);
  }
  deletePlaylist(req: DeletePlaylistRequest): Promise<Ok> {
    return this.conn.call(LIBRARY, "delete-playlist", encodeRecord(req), decodeRecord<Ok>);
  }
  blockAccount(req: BlockAccountRequest): Promise<Ok> {
    return this.conn.call(LIBRARY, "block-account", encodeRecord(req), decodeRecord<Ok>);
  }
  unblockAccount(req: BlockAccountRequest): Promise<Ok> {
    return this.conn.call(LIBRARY, "unblock-account", encodeRecord(req), decodeRecord<Ok>);
  }
  listBlockedAccounts(page: Page = {}): Promise<BlockedAccountsResponse> {
    return this.conn.call(
      LIBRARY,
      "list-blocked-accounts",
      encodeRecord(page),
      decodeRecord<BlockedAccountsResponse>,
    );
  }
  reportContent(req: ReportContentRequest): Promise<ContentReport> {
    return this.conn.call(LIBRARY, "report-content", encodeRecord(req), decodeRecord<ContentReport>);
  }
  getArtwork(req: ArtworkRequest): Promise<CoverArt> {
    return this.artworkConnection().call(LIBRARY, "get-artwork", encodeRecord(req), decodeRecord<CoverArt>);
  }
  listArtworkCandidates(req: ArtworkRequest & { offset?: number; limit?: number }): Promise<ArtworkCandidates> {
    return this.conn.call(LIBRARY, "list-artwork-candidates", encodeRecord(req), decodeRecord<ArtworkCandidates>);
  }
  getArtworkCandidate(req: ArtworkRequest & { candidate_id: string }): Promise<CoverArt> {
    return this.artworkConnection().call(LIBRARY, "get-artwork-candidate", encodeRecord(req), decodeRecord<CoverArt>);
  }
  setArtwork(req: SetArtworkRequest): Promise<Ok> {
    return this.conn.call(LIBRARY, "set-artwork", encodeRecord(req), decodeRecord<Ok>);
  }
  getCoverArt(req: CoverArtRequest): Promise<CoverArt> {
    return this.artworkConnection().call(LIBRARY, "get-cover-art", encodeRecord(req), decodeRecord<CoverArt>);
  }
  getAudiobookProgress(req: AudiobookProgressRequest): Promise<AudiobookProgressResponse> {
    return this.conn.call(
      LIBRARY,
      "get-audiobook-progress",
      encodeRecord(req),
      decodeRecord<AudiobookProgressResponse>,
    );
  }
  updateAudiobookProgress(req: UpdateAudiobookProgressRequest): Promise<AudiobookProgress> {
    return this.conn.call(
      LIBRARY,
      "update-audiobook-progress",
      encodeRecord(req),
      decodeRecord<AudiobookProgress>,
    );
  }
}

export class PlayerService {
  constructor(private readonly conn: CsilConnection) {}

  listPlayers(req: ListPlayersRequest = {}): Promise<ListPlayersResponse> {
    return this.conn.call(PLAYER, "list-players", encodeRecord(req), decodeRecord<ListPlayersResponse>);
  }
  getState(req: SubscribeRequest): Promise<PlayerState> {
    return this.conn.call(PLAYER, "get-state", encodeRecord(req), decodeRecord<PlayerState>);
  }
  control(req: CommandRequest): Promise<PlayerState> {
    return this.conn.call(PLAYER, "control", encodeCommandRequest(req), decodeRecord<PlayerState>);
  }
  enableShare(req: EnableShareRequest = {}): Promise<ShareResult> {
    return this.conn.call(PLAYER, "enable-share", encodeRecord(req), decodeRecord<ShareResult>);
  }
  disableShare(req: DisableShareRequest): Promise<Ok> {
    return this.conn.call(PLAYER, "disable-share", encodeRecord(req), decodeRecord<Ok>);
  }
  getShareAccess(req: ShareAccessRequest): Promise<ShareAccessInfo> {
    return this.conn.call(PLAYER, "get-share-access", encodeRecord(req), decodeRecord<ShareAccessInfo>);
  }
  setShareAccess(req: SetShareAccessRequest): Promise<ShareAccessInfo> {
    return this.conn.call(PLAYER, "set-share-access", encodeRecord(req), decodeRecord<ShareAccessInfo>);
  }

  /** Open a subscription to a shared target's live `PlayerState`. Sends the
   * `subscribe` channel request, and fans decoded states to `onState`. Returns an
   * unsubscribe function. Server pushes carry `player_id`, so a single channel
   * handler can serve many players; the caller filters. */
  subscribe(req: SubscribeRequest, onState: (state: PlayerState) => void): () => void {
    const off = this.conn.onChannel(PLAYER, "subscribe", (payload) => {
      onState(decodeRecord<PlayerState>(payload));
    });
    this.conn.sendChannel(PLAYER, "subscribe", encodeRecord(req));
    return () => {
      off();
      if (this.conn.connectionState === "ready") {
        this.conn.sendChannel(PLAYER, "subscribe", encodeRecord({ ...req, active: false }));
      }
    };
  }

  onState(onState: (state: PlayerState) => void): () => void {
    return this.conn.onChannel(PLAYER, "subscribe", (payload) => {
      onState(decodeRecord<PlayerState>(payload));
    });
  }

  setSubscription(player_id: string, active: boolean): void {
    this.conn.sendChannel(PLAYER, "subscribe", encodeRecord({ player_id, active }));
  }
}

export class ChangeService {
  constructor(private readonly conn: CsilConnection) {}

  onChange(onChange: (change: DataChange) => void): () => void {
    return this.conn.onChannel(CHANGE, "watch", (payload) => {
      onChange(decodeRecord<DataChange>(payload));
    });
  }

  setWatching(active: boolean): void {
    const request: WatchChangesRequest = { active };
    this.conn.sendChannel(CHANGE, "watch", encodeRecord(request));
  }
}

export class AdminService {
  constructor(private readonly conn: CsilConnection) {}

  listAccounts(page: Page = {}): Promise<ListAccountsResponse> {
    return this.conn.call(ADMIN, "list-accounts", encodeRecord(page), decodeRecord<ListAccountsResponse>);
  }
  setLibraryEditor(req: { account_id: string; enabled: boolean }): Promise<Ok> {
    return this.conn.call(ADMIN, "set-library-editor", encodeRecord(req), decodeRecord<Ok>);
  }
  setRole(req: SetRoleRequest): Promise<Account> {
    return this.conn.call(ADMIN, "set-role", encodeRecord(req), decodeRecord<Account>);
  }
  deleteAccount(req: AdminDeleteAccountRequest): Promise<Ok> {
    return this.conn.call(ADMIN, "delete-account", encodeRecord(req), decodeRecord<Ok>);
  }
  trustDomain(req: TrustDomainRequest): Promise<TrustedDomains> {
    return this.conn.call(ADMIN, "trust-domain", encodeRecord(req), decodeRecord<TrustedDomains>);
  }
  listTrustedDomains(page: Page = {}): Promise<TrustedDomains> {
    return this.conn.call(ADMIN, "list-trusted-domains", encodeRecord(page), decodeRecord<TrustedDomains>);
  }
  listTrustedIdentities(page: Page = {}): Promise<TrustedIdentities> {
    return this.conn.call(ADMIN, "list-trusted-identities", encodeRecord(page), decodeRecord<TrustedIdentities>);
  }
  trustIdentity(req: TrustIdentityRequest): Promise<TrustedIdentities> {
    return this.conn.call(ADMIN, "trust-identity", encodeRecord(req), decodeRecord<TrustedIdentities>);
  }
  revokeTrustedIdentity(req: RevokeTrustedIdentityRequest): Promise<TrustedIdentities> {
    return this.conn.call(ADMIN, "revoke-trusted-identity", encodeRecord(req), decodeRecord<TrustedIdentities>);
  }
  listNodes(page: Page = {}): Promise<ListNodesResponse> {
    return this.conn.call(ADMIN, "list-nodes", encodeRecord(page), decodeRecord<ListNodesResponse>);
  }
  renameNode(node_id: string, friendly_name: string): Promise<NodeInfo> {
    return this.conn.call(ADMIN, "rename-node", encodeRecord({ node_id, friendly_name }), decodeRecord<NodeInfo>);
  }
  renameDevice(device_id: string, friendly_name: string): Promise<DeviceInfo> {
    return this.conn.call(ADMIN, "rename-device", encodeRecord({ device_id, friendly_name }), decodeRecord<DeviceInfo>);
  }
  setDeviceAccess(req: SetDeviceAccessRequest): Promise<DeviceInfo> {
    return this.conn.call(ADMIN, "set-device-access", encodeRecord(req), decodeRecord<DeviceInfo>);
  }
  listGroups(page: Page = {}): Promise<ListGroupsResponse> {
    return this.conn.call(ADMIN, "list-groups", encodeRecord(page), decodeRecord<ListGroupsResponse>);
  }
  createGroup(name: string): Promise<GroupInfo> {
    return this.conn.call(ADMIN, "create-group", encodeRecord({ name }), decodeRecord<GroupInfo>);
  }
  setGroupMembers(group_id: string, member_account_ids: string[]): Promise<GroupInfo> {
    return this.conn.call(ADMIN, "set-group-members", encodeRecord({ group_id, member_account_ids }), decodeRecord<GroupInfo>);
  }
  deleteGroup(group_id: string): Promise<Ok> {
    return this.conn.call(ADMIN, "delete-group", encodeRecord({ group_id }), decodeRecord<Ok>);
  }
  listSatelliteTokens(page: Page = {}): Promise<ListSatelliteTokensResponse> {
    return this.conn.call(ADMIN, "list-satellite-tokens", encodeRecord(page), decodeRecord<ListSatelliteTokensResponse>);
  }
  createNodeToken(req: CreateNodeTokenRequest = { default_group_ids: ["everyone"] }): Promise<NodeTokenResult> {
    return this.conn.call(ADMIN, "create-node-token", encodeRecord(req), decodeRecord<NodeTokenResult>);
  }
  revokeSatelliteToken(satellite_id: string): Promise<Ok> {
    return this.conn.call(ADMIN, "revoke-satellite-token", encodeRecord({ satellite_id }), decodeRecord<Ok>);
  }
  importTrack(req: ImportTrackRequest): Promise<ImportResult> {
    return this.conn.call(ADMIN, "import-track", encodeRecord(req), decodeRecord<ImportResult>, 300_000);
  }
  beginImport(req: BeginImportRequest): Promise<BeginImportResult> {
    return this.conn.call(
      ADMIN,
      "begin-import",
      encodeRecord(req),
      decodeRecord<BeginImportResult>,
      300_000,
    );
  }
  importChunk(req: ImportChunkRequest): Promise<Ok> {
    return this.conn.call(ADMIN, "import-chunk", encodeRecord(req), decodeRecord<Ok>, 120_000);
  }
  finishImport(req: FinishImportRequest): Promise<ImportResult> {
    return this.conn.call(
      ADMIN,
      "finish-import",
      encodeRecord(req),
      decodeRecord<ImportResult>,
      300_000,
    );
  }
  cancelImport(req: CancelImportRequest): Promise<Ok> {
    return this.conn.call(ADMIN, "cancel-import", encodeRecord(req), decodeRecord<Ok>);
  }
  getSettings(page: Page = {}): Promise<Settings> {
    return this.conn.call(ADMIN, "get-settings", encodeRecord(page), decodeRecord<Settings>);
  }
  setSetting(req: SetSettingRequest): Promise<Settings> {
    return this.conn.call(ADMIN, "set-setting", encodeRecord(req), decodeRecord<Settings>);
  }
  resyncLibrary(page: Page = {}): Promise<LibraryResyncStatus> {
    return this.conn.call(
      ADMIN,
      "resync-library",
      encodeRecord(page),
      decodeRecord<LibraryResyncStatus>,
    );
  }
  getResyncStatus(page: Page = {}): Promise<LibraryResyncStatus> {
    return this.conn.call(
      ADMIN,
      "get-resync-status",
      encodeRecord(page),
      decodeRecord<LibraryResyncStatus>,
    );
  }
  listContentReports(page: Page = {}): Promise<ListContentReportsResponse> {
    return this.conn.call(
      ADMIN,
      "list-content-reports",
      encodeRecord(page),
      decodeRecord<ListContentReportsResponse>,
    );
  }
  updateContentReportStatus(req: UpdateContentReportStatusRequest): Promise<ContentReport> {
    return this.conn.call(
      ADMIN,
      "update-content-report-status",
      encodeRecord(req),
      decodeRecord<ContentReport>,
    );
  }
}

export class NodeService {
  constructor(private readonly conn: CsilConnection) {}
  register(req: RegisterNodeRequest): Promise<RegisterNodeResponse> {
    return this.conn.call(NODE, "register", encodeRecord(req), decodeRecord<RegisterNodeResponse>);
  }
  report(report: NodeReport): void {
    this.conn.sendChannel(NODE, "session", encodeRecord(report));
  }
}

/** The MediaService bidi stream (§5). One stream per connection: the client
 * sends `MediaControl`, the server pushes `MediaEvent`s (header, chunks, end,
 * error). The `PlayerController` drives this. */
export class MediaStream {
  private off?: () => void;

  constructor(private readonly conn: CsilConnection) {}

  /** Begin listening for server-pushed media events. */
  listen(onEvent: (event: MediaEvent) => void): void {
    this.off?.();
    this.off = this.conn.onChannel(MEDIA, "stream", (payload) => {
      onEvent(decodeRecord<MediaEvent>(payload));
    });
  }

  /** Send a control message up the stream (open/seek/pause/resume/stop). */
  send(control: MediaControl): void {
    this.conn.sendChannel(MEDIA, "stream", encodeRecord(control));
  }

  dispose(): void {
    this.off?.();
    this.off = undefined;
  }
}

/** All service clients bound to one server connection. */
export class ServerApi {
  readonly session: SessionService;
  readonly library: LibraryService;
  readonly player: PlayerService;
  readonly admin: AdminService;
  readonly node: NodeService;
  readonly changes: ChangeService;

  constructor(readonly conn: CsilConnection, artworkConnections: CsilConnection[] = [conn]) {
    this.session = new SessionService(conn);
    this.library = new LibraryService(conn, artworkConnections);
    this.player = new PlayerService(conn);
    this.admin = new AdminService(conn);
    this.node = new NodeService(conn);
    this.changes = new ChangeService(conn);
  }

  mediaStream(): MediaStream {
    return new MediaStream(this.conn);
  }
}
