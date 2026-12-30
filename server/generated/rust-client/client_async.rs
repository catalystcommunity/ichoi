//! Generated transport-agnostic service clients from CSIL specification

#![allow(async_fn_in_trait)]

use super::client::ClientError;
use super::codec::*;
use super::types::*;

/// The caller-supplied byte carrier: it performs the call named by `(service, op)`
/// with the already-encoded request bytes and returns the response bytes, or an
/// error. The generated client owns (de)serialization via the codec; the carrier
/// only moves bytes, so it can be HTTP, a queue, or an in-process loop.
pub trait AsyncTransport {
    async fn call(&self, service: &str, op: &str, req: &[u8]) -> Result<Vec<u8>, ClientError>;
}

/// Typed client for the SessionService service.
pub struct SessionAsyncClient<T: AsyncTransport> {
    #[allow(dead_code)]
    transport: T,
}

impl<T: AsyncTransport> SessionAsyncClient<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    /// authenticate (request/response).
    pub async fn authenticate(&self, req: AuthRequest) -> Result<SessionInfo, ClientError> {
        let csil_resp = self
            .transport
            .call("SessionService", "authenticate", &encode_auth_request(&req))
            .await?;
        decode_session_info(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// whoami (request/response).
    pub async fn whoami(&self, req: Page) -> Result<SessionInfo, ClientError> {
        let csil_resp = self
            .transport
            .call("SessionService", "whoami", &encode_page(&req))
            .await?;
        decode_session_info(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// logout (request/response).
    pub async fn logout(&self, req: Page) -> Result<Ok, ClientError> {
        let csil_resp = self
            .transport
            .call("SessionService", "logout", &encode_page(&req))
            .await?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// delete-account (request/response).
    pub async fn delete_account(&self, req: DeleteAccountRequest) -> Result<Ok, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "SessionService",
                "delete-account",
                &encode_delete_account_request(&req),
            )
            .await?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }
}

/// Typed client for the LibraryService service.
pub struct LibraryAsyncClient<T: AsyncTransport> {
    #[allow(dead_code)]
    transport: T,
}

impl<T: AsyncTransport> LibraryAsyncClient<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    /// list-libraries (request/response).
    pub async fn list_libraries(&self, req: Page) -> Result<LibrariesResponse, ClientError> {
        let csil_resp = self
            .transport
            .call("LibraryService", "list-libraries", &encode_page(&req))
            .await?;
        decode_libraries_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-music-folders (request/response).
    pub async fn list_music_folders(&self, req: Page) -> Result<MusicFolders, ClientError> {
        let csil_resp = self
            .transport
            .call("LibraryService", "list-music-folders", &encode_page(&req))
            .await?;
        decode_music_folders(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-music-folder (request/response).
    pub async fn get_music_folder(
        &self,
        req: MusicFolder,
    ) -> Result<MusicFolderDetail, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "LibraryService",
                "get-music-folder",
                &encode_music_folder(&req),
            )
            .await?;
        decode_music_folder_detail(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-albums (request/response).
    pub async fn list_albums(&self, req: BrowseRequest) -> Result<AlbumsResponse, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "LibraryService",
                "list-albums",
                &encode_browse_request(&req),
            )
            .await?;
        decode_albums_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-artists (request/response).
    pub async fn list_artists(&self, req: BrowseRequest) -> Result<ArtistsResponse, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "LibraryService",
                "list-artists",
                &encode_browse_request(&req),
            )
            .await?;
        decode_artists_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-album (request/response).
    pub async fn get_album(&self, req: AlbumRequest) -> Result<AlbumDetail, ClientError> {
        let csil_resp = self
            .transport
            .call("LibraryService", "get-album", &encode_album_request(&req))
            .await?;
        decode_album_detail(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-artist (request/response).
    pub async fn get_artist(&self, req: ArtistRequest) -> Result<ArtistDetail, ClientError> {
        let csil_resp = self
            .transport
            .call("LibraryService", "get-artist", &encode_artist_request(&req))
            .await?;
        decode_artist_detail(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// search (request/response).
    pub async fn search(&self, req: SearchRequest) -> Result<SearchResponse, ClientError> {
        let csil_resp = self
            .transport
            .call("LibraryService", "search", &encode_search_request(&req))
            .await?;
        decode_search_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// export-manifest (request/response).
    pub async fn export_manifest(
        &self,
        req: ExportManifestRequest,
    ) -> Result<ExportManifest, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "LibraryService",
                "export-manifest",
                &encode_export_manifest_request(&req),
            )
            .await?;
        decode_export_manifest(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// export-chunk (request/response).
    pub async fn export_chunk(&self, req: ExportChunkRequest) -> Result<ExportChunk, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "LibraryService",
                "export-chunk",
                &encode_export_chunk_request(&req),
            )
            .await?;
        decode_export_chunk(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-playlists (request/response).
    pub async fn list_playlists(
        &self,
        req: BrowseRequest,
    ) -> Result<PlaylistsResponse, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "LibraryService",
                "list-playlists",
                &encode_browse_request(&req),
            )
            .await?;
        decode_playlists_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-playlist (request/response).
    pub async fn get_playlist(&self, req: PlaylistRequest) -> Result<PlaylistDetail, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "LibraryService",
                "get-playlist",
                &encode_playlist_request(&req),
            )
            .await?;
        decode_playlist_detail(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// delete-playlist (request/response).
    pub async fn delete_playlist(&self, req: DeletePlaylistRequest) -> Result<Ok, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "LibraryService",
                "delete-playlist",
                &encode_delete_playlist_request(&req),
            )
            .await?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// block-account (request/response).
    pub async fn block_account(&self, req: BlockAccountRequest) -> Result<Ok, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "LibraryService",
                "block-account",
                &encode_block_account_request(&req),
            )
            .await?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// unblock-account (request/response).
    pub async fn unblock_account(&self, req: BlockAccountRequest) -> Result<Ok, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "LibraryService",
                "unblock-account",
                &encode_block_account_request(&req),
            )
            .await?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-blocked-accounts (request/response).
    pub async fn list_blocked_accounts(
        &self,
        req: Page,
    ) -> Result<BlockedAccountsResponse, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "LibraryService",
                "list-blocked-accounts",
                &encode_page(&req),
            )
            .await?;
        decode_blocked_accounts_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-cover-art (request/response).
    pub async fn get_cover_art(&self, req: CoverArtRequest) -> Result<CoverArt, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "LibraryService",
                "get-cover-art",
                &encode_cover_art_request(&req),
            )
            .await?;
        decode_cover_art(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-artwork (request/response).
    pub async fn get_artwork(&self, req: ArtworkRequest) -> Result<CoverArt, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "LibraryService",
                "get-artwork",
                &encode_artwork_request(&req),
            )
            .await?;
        decode_cover_art(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-artwork-candidates (request/response).
    pub async fn list_artwork_candidates(
        &self,
        req: ArtworkCandidatesRequest,
    ) -> Result<ArtworkCandidates, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "LibraryService",
                "list-artwork-candidates",
                &encode_artwork_candidates_request(&req),
            )
            .await?;
        decode_artwork_candidates(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-artwork-candidate (request/response).
    pub async fn get_artwork_candidate(
        &self,
        req: ArtworkCandidateRequest,
    ) -> Result<CoverArt, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "LibraryService",
                "get-artwork-candidate",
                &encode_artwork_candidate_request(&req),
            )
            .await?;
        decode_cover_art(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// set-artwork (request/response).
    pub async fn set_artwork(&self, req: SetArtworkRequest) -> Result<Ok, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "LibraryService",
                "set-artwork",
                &encode_set_artwork_request(&req),
            )
            .await?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-audiobook-progress (request/response).
    pub async fn get_audiobook_progress(
        &self,
        req: AudiobookProgressRequest,
    ) -> Result<AudiobookProgressResponse, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "LibraryService",
                "get-audiobook-progress",
                &encode_audiobook_progress_request(&req),
            )
            .await?;
        decode_audiobook_progress_response(&csil_resp)
            .map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// update-audiobook-progress (request/response).
    pub async fn update_audiobook_progress(
        &self,
        req: UpdateAudiobookProgressRequest,
    ) -> Result<AudiobookProgress, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "LibraryService",
                "update-audiobook-progress",
                &encode_update_audiobook_progress_request(&req),
            )
            .await?;
        decode_audiobook_progress(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// report-content (request/response).
    pub async fn report_content(
        &self,
        req: ReportContentRequest,
    ) -> Result<ContentReport, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "LibraryService",
                "report-content",
                &encode_report_content_request(&req),
            )
            .await?;
        decode_content_report(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }
}

/// Typed client for the PlayerService service.
pub struct PlayerAsyncClient<T: AsyncTransport> {
    #[allow(dead_code)]
    transport: T,
}

impl<T: AsyncTransport> PlayerAsyncClient<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    /// list-players (request/response).
    pub async fn list_players(
        &self,
        req: ListPlayersRequest,
    ) -> Result<ListPlayersResponse, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "PlayerService",
                "list-players",
                &encode_list_players_request(&req),
            )
            .await?;
        decode_list_players_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-state (request/response).
    pub async fn get_state(&self, req: SubscribeRequest) -> Result<PlayerState, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "PlayerService",
                "get-state",
                &encode_subscribe_request(&req),
            )
            .await?;
        decode_player_state(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    // channel operation `subscribe` is not part of the RPC client

    /// control (request/response).
    pub async fn control(&self, req: CommandRequest) -> Result<PlayerState, ClientError> {
        let csil_resp = self
            .transport
            .call("PlayerService", "control", &encode_command_request(&req))
            .await?;
        decode_player_state(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// enable-share (request/response).
    pub async fn enable_share(&self, req: EnableShareRequest) -> Result<ShareResult, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "PlayerService",
                "enable-share",
                &encode_enable_share_request(&req),
            )
            .await?;
        decode_share_result(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// disable-share (request/response).
    pub async fn disable_share(&self, req: DisableShareRequest) -> Result<Ok, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "PlayerService",
                "disable-share",
                &encode_disable_share_request(&req),
            )
            .await?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-share-access (request/response).
    pub async fn get_share_access(
        &self,
        req: ShareAccessRequest,
    ) -> Result<ShareAccessInfo, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "PlayerService",
                "get-share-access",
                &encode_share_access_request(&req),
            )
            .await?;
        decode_share_access_info(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// set-share-access (request/response).
    pub async fn set_share_access(
        &self,
        req: SetShareAccessRequest,
    ) -> Result<ShareAccessInfo, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "PlayerService",
                "set-share-access",
                &encode_set_share_access_request(&req),
            )
            .await?;
        decode_share_access_info(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }
}

/// Typed client for the MediaService service.
pub struct MediaAsyncClient<T: AsyncTransport> {
    #[allow(dead_code)]
    transport: T,
}

impl<T: AsyncTransport> MediaAsyncClient<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    // channel operation `stream` is not part of the RPC client
}

/// Typed client for the NodeService service.
pub struct NodeAsyncClient<T: AsyncTransport> {
    #[allow(dead_code)]
    transport: T,
}

impl<T: AsyncTransport> NodeAsyncClient<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    /// register (request/response).
    pub async fn register(
        &self,
        req: RegisterNodeRequest,
    ) -> Result<RegisterNodeResponse, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "NodeService",
                "register",
                &encode_register_node_request(&req),
            )
            .await?;
        decode_register_node_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    // channel operation `session` is not part of the RPC client
}

/// Typed client for the AdminService service.
pub struct AdminAsyncClient<T: AsyncTransport> {
    #[allow(dead_code)]
    transport: T,
}

impl<T: AsyncTransport> AdminAsyncClient<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    /// list-accounts (request/response).
    pub async fn list_accounts(&self, req: Page) -> Result<ListAccountsResponse, ClientError> {
        let csil_resp = self
            .transport
            .call("AdminService", "list-accounts", &encode_page(&req))
            .await?;
        decode_list_accounts_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// set-role (request/response).
    pub async fn set_role(&self, req: SetRoleRequest) -> Result<Account, ClientError> {
        let csil_resp = self
            .transport
            .call("AdminService", "set-role", &encode_set_role_request(&req))
            .await?;
        decode_account(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// set-library-editor (request/response).
    pub async fn set_library_editor(
        &self,
        req: SetLibraryEditorRequest,
    ) -> Result<Ok, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "set-library-editor",
                &encode_set_library_editor_request(&req),
            )
            .await?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// delete-account (request/response).
    pub async fn delete_account(&self, req: AdminDeleteAccountRequest) -> Result<Ok, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "delete-account",
                &encode_admin_delete_account_request(&req),
            )
            .await?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// trust-domain (request/response).
    pub async fn trust_domain(
        &self,
        req: TrustDomainRequest,
    ) -> Result<TrustedDomains, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "trust-domain",
                &encode_trust_domain_request(&req),
            )
            .await?;
        decode_trusted_domains(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-trusted-domains (request/response).
    pub async fn list_trusted_domains(&self, req: Page) -> Result<TrustedDomains, ClientError> {
        let csil_resp = self
            .transport
            .call("AdminService", "list-trusted-domains", &encode_page(&req))
            .await?;
        decode_trusted_domains(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-trusted-identities (request/response).
    pub async fn list_trusted_identities(
        &self,
        req: Page,
    ) -> Result<TrustedIdentities, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "list-trusted-identities",
                &encode_page(&req),
            )
            .await?;
        decode_trusted_identities(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// trust-identity (request/response).
    pub async fn trust_identity(
        &self,
        req: TrustIdentityRequest,
    ) -> Result<TrustedIdentities, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "trust-identity",
                &encode_trust_identity_request(&req),
            )
            .await?;
        decode_trusted_identities(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// revoke-trusted-identity (request/response).
    pub async fn revoke_trusted_identity(
        &self,
        req: RevokeTrustedIdentityRequest,
    ) -> Result<TrustedIdentities, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "revoke-trusted-identity",
                &encode_revoke_trusted_identity_request(&req),
            )
            .await?;
        decode_trusted_identities(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-nodes (request/response).
    pub async fn list_nodes(&self, req: Page) -> Result<ListNodesResponse, ClientError> {
        let csil_resp = self
            .transport
            .call("AdminService", "list-nodes", &encode_page(&req))
            .await?;
        decode_list_nodes_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// rename-node (request/response).
    pub async fn rename_node(&self, req: RenameNodeRequest) -> Result<NodeInfo, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "rename-node",
                &encode_rename_node_request(&req),
            )
            .await?;
        decode_node_info(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// rename-device (request/response).
    pub async fn rename_device(&self, req: RenameDeviceRequest) -> Result<DeviceInfo, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "rename-device",
                &encode_rename_device_request(&req),
            )
            .await?;
        decode_device_info(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// set-device-access (request/response).
    pub async fn set_device_access(
        &self,
        req: SetDeviceAccessRequest,
    ) -> Result<DeviceInfo, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "set-device-access",
                &encode_set_device_access_request(&req),
            )
            .await?;
        decode_device_info(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-groups (request/response).
    pub async fn list_groups(&self, req: Page) -> Result<ListGroupsResponse, ClientError> {
        let csil_resp = self
            .transport
            .call("AdminService", "list-groups", &encode_page(&req))
            .await?;
        decode_list_groups_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// create-group (request/response).
    pub async fn create_group(&self, req: CreateGroupRequest) -> Result<GroupInfo, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "create-group",
                &encode_create_group_request(&req),
            )
            .await?;
        decode_group_info(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// set-group-members (request/response).
    pub async fn set_group_members(
        &self,
        req: SetGroupMembersRequest,
    ) -> Result<GroupInfo, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "set-group-members",
                &encode_set_group_members_request(&req),
            )
            .await?;
        decode_group_info(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// delete-group (request/response).
    pub async fn delete_group(&self, req: DeleteGroupRequest) -> Result<Ok, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "delete-group",
                &encode_delete_group_request(&req),
            )
            .await?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-satellite-tokens (request/response).
    pub async fn list_satellite_tokens(
        &self,
        req: Page,
    ) -> Result<ListSatelliteTokensResponse, ClientError> {
        let csil_resp = self
            .transport
            .call("AdminService", "list-satellite-tokens", &encode_page(&req))
            .await?;
        decode_list_satellite_tokens_response(&csil_resp)
            .map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// create-node-token (request/response).
    pub async fn create_node_token(
        &self,
        req: CreateNodeTokenRequest,
    ) -> Result<NodeTokenResult, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "create-node-token",
                &encode_create_node_token_request(&req),
            )
            .await?;
        decode_node_token_result(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// revoke-satellite-token (request/response).
    pub async fn revoke_satellite_token(
        &self,
        req: RevokeSatelliteTokenRequest,
    ) -> Result<Ok, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "revoke-satellite-token",
                &encode_revoke_satellite_token_request(&req),
            )
            .await?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// import-track (request/response).
    pub async fn import_track(&self, req: ImportTrackRequest) -> Result<ImportResult, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "import-track",
                &encode_import_track_request(&req),
            )
            .await?;
        decode_import_result(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// begin-import (request/response).
    pub async fn begin_import(
        &self,
        req: BeginImportRequest,
    ) -> Result<BeginImportResult, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "begin-import",
                &encode_begin_import_request(&req),
            )
            .await?;
        decode_begin_import_result(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// import-chunk (request/response).
    pub async fn import_chunk(&self, req: ImportChunkRequest) -> Result<Ok, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "import-chunk",
                &encode_import_chunk_request(&req),
            )
            .await?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// finish-import (request/response).
    pub async fn finish_import(
        &self,
        req: FinishImportRequest,
    ) -> Result<ImportResult, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "finish-import",
                &encode_finish_import_request(&req),
            )
            .await?;
        decode_import_result(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// cancel-import (request/response).
    pub async fn cancel_import(&self, req: CancelImportRequest) -> Result<Ok, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "cancel-import",
                &encode_cancel_import_request(&req),
            )
            .await?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-settings (request/response).
    pub async fn get_settings(&self, req: Page) -> Result<Settings, ClientError> {
        let csil_resp = self
            .transport
            .call("AdminService", "get-settings", &encode_page(&req))
            .await?;
        decode_settings(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// set-setting (request/response).
    pub async fn set_setting(&self, req: SetSettingRequest) -> Result<Settings, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "set-setting",
                &encode_set_setting_request(&req),
            )
            .await?;
        decode_settings(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// resync-library (request/response).
    pub async fn resync_library(&self, req: Page) -> Result<LibraryResyncStatus, ClientError> {
        let csil_resp = self
            .transport
            .call("AdminService", "resync-library", &encode_page(&req))
            .await?;
        decode_library_resync_status(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-resync-status (request/response).
    pub async fn get_resync_status(&self, req: Page) -> Result<LibraryResyncStatus, ClientError> {
        let csil_resp = self
            .transport
            .call("AdminService", "get-resync-status", &encode_page(&req))
            .await?;
        decode_library_resync_status(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-content-reports (request/response).
    pub async fn list_content_reports(
        &self,
        req: Page,
    ) -> Result<ListContentReportsResponse, ClientError> {
        let csil_resp = self
            .transport
            .call("AdminService", "list-content-reports", &encode_page(&req))
            .await?;
        decode_list_content_reports_response(&csil_resp)
            .map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// update-content-report-status (request/response).
    pub async fn update_content_report_status(
        &self,
        req: UpdateContentReportStatusRequest,
    ) -> Result<ContentReport, ClientError> {
        let csil_resp = self
            .transport
            .call(
                "AdminService",
                "update-content-report-status",
                &encode_update_content_report_status_request(&req),
            )
            .await?;
        decode_content_report(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }
}

/// Typed client for the ChangeService service.
pub struct ChangeAsyncClient<T: AsyncTransport> {
    #[allow(dead_code)]
    transport: T,
}

impl<T: AsyncTransport> ChangeAsyncClient<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    // channel operation `watch` is not part of the RPC client
}
