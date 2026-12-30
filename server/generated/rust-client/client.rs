//! Generated transport-agnostic service clients from CSIL specification

use super::codec::*;
use super::types::*;

/// Error from a generated client call: a structured error the service returned,
/// or a transport-level failure. The caller-supplied `Transport` decides how an
/// error response maps onto `Service`.
#[derive(Debug, Clone)]
pub enum ClientError {
    Service { code: i64, message: String },
    Transport(String),
    ApplicationServiceError(Box<ServiceError>),
    Decode(String),
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClientError::Service { code, message } => write!(f, "service error {code}: {message}"),
            Self::ApplicationServiceError(e) => write!(f, "application error: {e:?}"),
            Self::Decode(msg) => write!(f, "invalid reply: {msg}"),
            ClientError::Transport(msg) => write!(f, "transport error: {msg}"),
        }
    }
}

impl std::error::Error for ClientError {}

/// The caller-supplied byte carrier: it performs the call named by `(service, op)`
/// with the already-encoded request bytes and returns the response bytes, or an
/// error. The generated client owns (de)serialization via the codec; the carrier
/// only moves bytes, so it can be HTTP, a queue, or an in-process loop.
pub trait Transport {
    fn call(&self, service: &str, op: &str, req: &[u8]) -> Result<Vec<u8>, ClientError>;
}
impl From<CsilCborError> for ClientError {
    fn from(error: CsilCborError) -> Self {
        Self::Decode(error.0)
    }
}

/// Resolve a status-zero RPC reply before returning its payload to the client.
pub fn resolve_rpc_reply(
    service: &str,
    op: &str,
    variant: Option<&str>,
    payload: Vec<u8>,
) -> Result<Vec<u8>, ClientError> {
    match (service, op) {
        ("SessionService", "authenticate") => match variant {
            Some("SessionInfo") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("SessionService", "whoami") => match variant {
            Some("SessionInfo") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("SessionService", "logout") => match variant {
            Some("Ok") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("SessionService", "delete-account") => match variant {
            Some("Ok") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "list-libraries") => match variant {
            Some("LibrariesResponse") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "list-music-folders") => match variant {
            Some("MusicFolders") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "get-music-folder") => match variant {
            Some("MusicFolderDetail") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "list-albums") => match variant {
            Some("AlbumsResponse") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "list-artists") => match variant {
            Some("ArtistsResponse") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "get-album") => match variant {
            Some("AlbumDetail") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "get-artist") => match variant {
            Some("ArtistDetail") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "search") => match variant {
            Some("SearchResponse") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "export-manifest") => match variant {
            Some("ExportManifest") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "export-chunk") => match variant {
            Some("ExportChunk") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "list-playlists") => match variant {
            Some("PlaylistsResponse") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "get-playlist") => match variant {
            Some("PlaylistDetail") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "delete-playlist") => match variant {
            Some("Ok") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "block-account") => match variant {
            Some("Ok") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "unblock-account") => match variant {
            Some("Ok") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "list-blocked-accounts") => match variant {
            Some("BlockedAccountsResponse") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "get-cover-art") => match variant {
            Some("CoverArt") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "get-artwork") => match variant {
            Some("CoverArt") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "list-artwork-candidates") => match variant {
            Some("ArtworkCandidates") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "get-artwork-candidate") => match variant {
            Some("CoverArt") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "set-artwork") => match variant {
            Some("Ok") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "get-audiobook-progress") => match variant {
            Some("AudiobookProgressResponse") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "update-audiobook-progress") => match variant {
            Some("AudiobookProgress") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("LibraryService", "report-content") => match variant {
            Some("ContentReport") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("PlayerService", "list-players") => match variant {
            Some("ListPlayersResponse") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("PlayerService", "get-state") => match variant {
            Some("PlayerState") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("PlayerService", "control") => match variant {
            Some("PlayerState") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("PlayerService", "enable-share") => match variant {
            Some("ShareResult") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("PlayerService", "disable-share") => match variant {
            Some("Ok") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("PlayerService", "get-share-access") => match variant {
            Some("ShareAccessInfo") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("PlayerService", "set-share-access") => match variant {
            Some("ShareAccessInfo") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("NodeService", "register") => match variant {
            Some("RegisterNodeResponse") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "list-accounts") => match variant {
            Some("ListAccountsResponse") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "set-role") => match variant {
            Some("Account") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "set-library-editor") => match variant {
            Some("Ok") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "delete-account") => match variant {
            Some("Ok") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "trust-domain") => match variant {
            Some("TrustedDomains") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "list-trusted-domains") => match variant {
            Some("TrustedDomains") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "list-trusted-identities") => match variant {
            Some("TrustedIdentities") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "trust-identity") => match variant {
            Some("TrustedIdentities") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "revoke-trusted-identity") => match variant {
            Some("TrustedIdentities") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "list-nodes") => match variant {
            Some("ListNodesResponse") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "rename-node") => match variant {
            Some("NodeInfo") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "rename-device") => match variant {
            Some("DeviceInfo") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "set-device-access") => match variant {
            Some("DeviceInfo") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "list-groups") => match variant {
            Some("ListGroupsResponse") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "create-group") => match variant {
            Some("GroupInfo") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "set-group-members") => match variant {
            Some("GroupInfo") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "delete-group") => match variant {
            Some("Ok") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "list-satellite-tokens") => match variant {
            Some("ListSatelliteTokensResponse") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "create-node-token") => match variant {
            Some("NodeTokenResult") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "revoke-satellite-token") => match variant {
            Some("Ok") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "import-track") => match variant {
            Some("ImportResult") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "begin-import") => match variant {
            Some("BeginImportResult") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "import-chunk") => match variant {
            Some("Ok") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "finish-import") => match variant {
            Some("ImportResult") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "cancel-import") => match variant {
            Some("Ok") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "get-settings") => match variant {
            Some("Settings") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "set-setting") => match variant {
            Some("Settings") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "resync-library") => match variant {
            Some("LibraryResyncStatus") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "get-resync-status") => match variant {
            Some("LibraryResyncStatus") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "list-content-reports") => match variant {
            Some("ListContentReportsResponse") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        ("AdminService", "update-content-report-status") => match variant {
            Some("ContentReport") => Ok(payload),
            Some("ServiceError") => {
                let value = decode_service_error(&payload)?;
                Err(ClientError::ApplicationServiceError(Box::new(value)))
            }
            _ => Err(ClientError::Decode(format!(
                "invalid reply variant {variant:?}"
            ))),
        },
        _ => Ok(payload),
    }
}

/// Typed client for the SessionService service.
pub struct SessionClient<T: Transport> {
    #[allow(dead_code)]
    transport: T,
}

impl<T: Transport> SessionClient<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    /// authenticate (request/response).
    pub fn authenticate(&self, req: AuthRequest) -> Result<SessionInfo, ClientError> {
        let csil_resp =
            self.transport
                .call("SessionService", "authenticate", &encode_auth_request(&req))?;
        decode_session_info(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// whoami (request/response).
    pub fn whoami(&self, req: Page) -> Result<SessionInfo, ClientError> {
        let csil_resp = self
            .transport
            .call("SessionService", "whoami", &encode_page(&req))?;
        decode_session_info(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// logout (request/response).
    pub fn logout(&self, req: Page) -> Result<Ok, ClientError> {
        let csil_resp = self
            .transport
            .call("SessionService", "logout", &encode_page(&req))?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// delete-account (request/response).
    pub fn delete_account(&self, req: DeleteAccountRequest) -> Result<Ok, ClientError> {
        let csil_resp = self.transport.call(
            "SessionService",
            "delete-account",
            &encode_delete_account_request(&req),
        )?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }
}

/// Typed client for the LibraryService service.
pub struct LibraryClient<T: Transport> {
    #[allow(dead_code)]
    transport: T,
}

impl<T: Transport> LibraryClient<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    /// list-libraries (request/response).
    pub fn list_libraries(&self, req: Page) -> Result<LibrariesResponse, ClientError> {
        let csil_resp =
            self.transport
                .call("LibraryService", "list-libraries", &encode_page(&req))?;
        decode_libraries_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-music-folders (request/response).
    pub fn list_music_folders(&self, req: Page) -> Result<MusicFolders, ClientError> {
        let csil_resp =
            self.transport
                .call("LibraryService", "list-music-folders", &encode_page(&req))?;
        decode_music_folders(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-music-folder (request/response).
    pub fn get_music_folder(&self, req: MusicFolder) -> Result<MusicFolderDetail, ClientError> {
        let csil_resp = self.transport.call(
            "LibraryService",
            "get-music-folder",
            &encode_music_folder(&req),
        )?;
        decode_music_folder_detail(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-albums (request/response).
    pub fn list_albums(&self, req: BrowseRequest) -> Result<AlbumsResponse, ClientError> {
        let csil_resp = self.transport.call(
            "LibraryService",
            "list-albums",
            &encode_browse_request(&req),
        )?;
        decode_albums_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-artists (request/response).
    pub fn list_artists(&self, req: BrowseRequest) -> Result<ArtistsResponse, ClientError> {
        let csil_resp = self.transport.call(
            "LibraryService",
            "list-artists",
            &encode_browse_request(&req),
        )?;
        decode_artists_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-album (request/response).
    pub fn get_album(&self, req: AlbumRequest) -> Result<AlbumDetail, ClientError> {
        let csil_resp =
            self.transport
                .call("LibraryService", "get-album", &encode_album_request(&req))?;
        decode_album_detail(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-artist (request/response).
    pub fn get_artist(&self, req: ArtistRequest) -> Result<ArtistDetail, ClientError> {
        let csil_resp =
            self.transport
                .call("LibraryService", "get-artist", &encode_artist_request(&req))?;
        decode_artist_detail(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// search (request/response).
    pub fn search(&self, req: SearchRequest) -> Result<SearchResponse, ClientError> {
        let csil_resp =
            self.transport
                .call("LibraryService", "search", &encode_search_request(&req))?;
        decode_search_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// export-manifest (request/response).
    pub fn export_manifest(
        &self,
        req: ExportManifestRequest,
    ) -> Result<ExportManifest, ClientError> {
        let csil_resp = self.transport.call(
            "LibraryService",
            "export-manifest",
            &encode_export_manifest_request(&req),
        )?;
        decode_export_manifest(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// export-chunk (request/response).
    pub fn export_chunk(&self, req: ExportChunkRequest) -> Result<ExportChunk, ClientError> {
        let csil_resp = self.transport.call(
            "LibraryService",
            "export-chunk",
            &encode_export_chunk_request(&req),
        )?;
        decode_export_chunk(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-playlists (request/response).
    pub fn list_playlists(&self, req: BrowseRequest) -> Result<PlaylistsResponse, ClientError> {
        let csil_resp = self.transport.call(
            "LibraryService",
            "list-playlists",
            &encode_browse_request(&req),
        )?;
        decode_playlists_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-playlist (request/response).
    pub fn get_playlist(&self, req: PlaylistRequest) -> Result<PlaylistDetail, ClientError> {
        let csil_resp = self.transport.call(
            "LibraryService",
            "get-playlist",
            &encode_playlist_request(&req),
        )?;
        decode_playlist_detail(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// delete-playlist (request/response).
    pub fn delete_playlist(&self, req: DeletePlaylistRequest) -> Result<Ok, ClientError> {
        let csil_resp = self.transport.call(
            "LibraryService",
            "delete-playlist",
            &encode_delete_playlist_request(&req),
        )?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// block-account (request/response).
    pub fn block_account(&self, req: BlockAccountRequest) -> Result<Ok, ClientError> {
        let csil_resp = self.transport.call(
            "LibraryService",
            "block-account",
            &encode_block_account_request(&req),
        )?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// unblock-account (request/response).
    pub fn unblock_account(&self, req: BlockAccountRequest) -> Result<Ok, ClientError> {
        let csil_resp = self.transport.call(
            "LibraryService",
            "unblock-account",
            &encode_block_account_request(&req),
        )?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-blocked-accounts (request/response).
    pub fn list_blocked_accounts(&self, req: Page) -> Result<BlockedAccountsResponse, ClientError> {
        let csil_resp = self.transport.call(
            "LibraryService",
            "list-blocked-accounts",
            &encode_page(&req),
        )?;
        decode_blocked_accounts_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-cover-art (request/response).
    pub fn get_cover_art(&self, req: CoverArtRequest) -> Result<CoverArt, ClientError> {
        let csil_resp = self.transport.call(
            "LibraryService",
            "get-cover-art",
            &encode_cover_art_request(&req),
        )?;
        decode_cover_art(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-artwork (request/response).
    pub fn get_artwork(&self, req: ArtworkRequest) -> Result<CoverArt, ClientError> {
        let csil_resp = self.transport.call(
            "LibraryService",
            "get-artwork",
            &encode_artwork_request(&req),
        )?;
        decode_cover_art(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-artwork-candidates (request/response).
    pub fn list_artwork_candidates(
        &self,
        req: ArtworkCandidatesRequest,
    ) -> Result<ArtworkCandidates, ClientError> {
        let csil_resp = self.transport.call(
            "LibraryService",
            "list-artwork-candidates",
            &encode_artwork_candidates_request(&req),
        )?;
        decode_artwork_candidates(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-artwork-candidate (request/response).
    pub fn get_artwork_candidate(
        &self,
        req: ArtworkCandidateRequest,
    ) -> Result<CoverArt, ClientError> {
        let csil_resp = self.transport.call(
            "LibraryService",
            "get-artwork-candidate",
            &encode_artwork_candidate_request(&req),
        )?;
        decode_cover_art(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// set-artwork (request/response).
    pub fn set_artwork(&self, req: SetArtworkRequest) -> Result<Ok, ClientError> {
        let csil_resp = self.transport.call(
            "LibraryService",
            "set-artwork",
            &encode_set_artwork_request(&req),
        )?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-audiobook-progress (request/response).
    pub fn get_audiobook_progress(
        &self,
        req: AudiobookProgressRequest,
    ) -> Result<AudiobookProgressResponse, ClientError> {
        let csil_resp = self.transport.call(
            "LibraryService",
            "get-audiobook-progress",
            &encode_audiobook_progress_request(&req),
        )?;
        decode_audiobook_progress_response(&csil_resp)
            .map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// update-audiobook-progress (request/response).
    pub fn update_audiobook_progress(
        &self,
        req: UpdateAudiobookProgressRequest,
    ) -> Result<AudiobookProgress, ClientError> {
        let csil_resp = self.transport.call(
            "LibraryService",
            "update-audiobook-progress",
            &encode_update_audiobook_progress_request(&req),
        )?;
        decode_audiobook_progress(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// report-content (request/response).
    pub fn report_content(&self, req: ReportContentRequest) -> Result<ContentReport, ClientError> {
        let csil_resp = self.transport.call(
            "LibraryService",
            "report-content",
            &encode_report_content_request(&req),
        )?;
        decode_content_report(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }
}

/// Typed client for the PlayerService service.
pub struct PlayerClient<T: Transport> {
    #[allow(dead_code)]
    transport: T,
}

impl<T: Transport> PlayerClient<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    /// list-players (request/response).
    pub fn list_players(
        &self,
        req: ListPlayersRequest,
    ) -> Result<ListPlayersResponse, ClientError> {
        let csil_resp = self.transport.call(
            "PlayerService",
            "list-players",
            &encode_list_players_request(&req),
        )?;
        decode_list_players_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-state (request/response).
    pub fn get_state(&self, req: SubscribeRequest) -> Result<PlayerState, ClientError> {
        let csil_resp = self.transport.call(
            "PlayerService",
            "get-state",
            &encode_subscribe_request(&req),
        )?;
        decode_player_state(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    // channel operation `subscribe` is not part of the RPC client

    /// control (request/response).
    pub fn control(&self, req: CommandRequest) -> Result<PlayerState, ClientError> {
        let csil_resp =
            self.transport
                .call("PlayerService", "control", &encode_command_request(&req))?;
        decode_player_state(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// enable-share (request/response).
    pub fn enable_share(&self, req: EnableShareRequest) -> Result<ShareResult, ClientError> {
        let csil_resp = self.transport.call(
            "PlayerService",
            "enable-share",
            &encode_enable_share_request(&req),
        )?;
        decode_share_result(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// disable-share (request/response).
    pub fn disable_share(&self, req: DisableShareRequest) -> Result<Ok, ClientError> {
        let csil_resp = self.transport.call(
            "PlayerService",
            "disable-share",
            &encode_disable_share_request(&req),
        )?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-share-access (request/response).
    pub fn get_share_access(
        &self,
        req: ShareAccessRequest,
    ) -> Result<ShareAccessInfo, ClientError> {
        let csil_resp = self.transport.call(
            "PlayerService",
            "get-share-access",
            &encode_share_access_request(&req),
        )?;
        decode_share_access_info(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// set-share-access (request/response).
    pub fn set_share_access(
        &self,
        req: SetShareAccessRequest,
    ) -> Result<ShareAccessInfo, ClientError> {
        let csil_resp = self.transport.call(
            "PlayerService",
            "set-share-access",
            &encode_set_share_access_request(&req),
        )?;
        decode_share_access_info(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }
}

/// Typed client for the MediaService service.
pub struct MediaClient<T: Transport> {
    #[allow(dead_code)]
    transport: T,
}

impl<T: Transport> MediaClient<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    // channel operation `stream` is not part of the RPC client
}

/// Typed client for the NodeService service.
pub struct NodeClient<T: Transport> {
    #[allow(dead_code)]
    transport: T,
}

impl<T: Transport> NodeClient<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    /// register (request/response).
    pub fn register(&self, req: RegisterNodeRequest) -> Result<RegisterNodeResponse, ClientError> {
        let csil_resp = self.transport.call(
            "NodeService",
            "register",
            &encode_register_node_request(&req),
        )?;
        decode_register_node_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    // channel operation `session` is not part of the RPC client
}

/// Typed client for the AdminService service.
pub struct AdminClient<T: Transport> {
    #[allow(dead_code)]
    transport: T,
}

impl<T: Transport> AdminClient<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    /// list-accounts (request/response).
    pub fn list_accounts(&self, req: Page) -> Result<ListAccountsResponse, ClientError> {
        let csil_resp = self
            .transport
            .call("AdminService", "list-accounts", &encode_page(&req))?;
        decode_list_accounts_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// set-role (request/response).
    pub fn set_role(&self, req: SetRoleRequest) -> Result<Account, ClientError> {
        let csil_resp =
            self.transport
                .call("AdminService", "set-role", &encode_set_role_request(&req))?;
        decode_account(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// set-library-editor (request/response).
    pub fn set_library_editor(&self, req: SetLibraryEditorRequest) -> Result<Ok, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "set-library-editor",
            &encode_set_library_editor_request(&req),
        )?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// delete-account (request/response).
    pub fn delete_account(&self, req: AdminDeleteAccountRequest) -> Result<Ok, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "delete-account",
            &encode_admin_delete_account_request(&req),
        )?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// trust-domain (request/response).
    pub fn trust_domain(&self, req: TrustDomainRequest) -> Result<TrustedDomains, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "trust-domain",
            &encode_trust_domain_request(&req),
        )?;
        decode_trusted_domains(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-trusted-domains (request/response).
    pub fn list_trusted_domains(&self, req: Page) -> Result<TrustedDomains, ClientError> {
        let csil_resp =
            self.transport
                .call("AdminService", "list-trusted-domains", &encode_page(&req))?;
        decode_trusted_domains(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-trusted-identities (request/response).
    pub fn list_trusted_identities(&self, req: Page) -> Result<TrustedIdentities, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "list-trusted-identities",
            &encode_page(&req),
        )?;
        decode_trusted_identities(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// trust-identity (request/response).
    pub fn trust_identity(
        &self,
        req: TrustIdentityRequest,
    ) -> Result<TrustedIdentities, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "trust-identity",
            &encode_trust_identity_request(&req),
        )?;
        decode_trusted_identities(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// revoke-trusted-identity (request/response).
    pub fn revoke_trusted_identity(
        &self,
        req: RevokeTrustedIdentityRequest,
    ) -> Result<TrustedIdentities, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "revoke-trusted-identity",
            &encode_revoke_trusted_identity_request(&req),
        )?;
        decode_trusted_identities(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-nodes (request/response).
    pub fn list_nodes(&self, req: Page) -> Result<ListNodesResponse, ClientError> {
        let csil_resp = self
            .transport
            .call("AdminService", "list-nodes", &encode_page(&req))?;
        decode_list_nodes_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// rename-node (request/response).
    pub fn rename_node(&self, req: RenameNodeRequest) -> Result<NodeInfo, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "rename-node",
            &encode_rename_node_request(&req),
        )?;
        decode_node_info(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// rename-device (request/response).
    pub fn rename_device(&self, req: RenameDeviceRequest) -> Result<DeviceInfo, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "rename-device",
            &encode_rename_device_request(&req),
        )?;
        decode_device_info(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// set-device-access (request/response).
    pub fn set_device_access(
        &self,
        req: SetDeviceAccessRequest,
    ) -> Result<DeviceInfo, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "set-device-access",
            &encode_set_device_access_request(&req),
        )?;
        decode_device_info(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-groups (request/response).
    pub fn list_groups(&self, req: Page) -> Result<ListGroupsResponse, ClientError> {
        let csil_resp = self
            .transport
            .call("AdminService", "list-groups", &encode_page(&req))?;
        decode_list_groups_response(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// create-group (request/response).
    pub fn create_group(&self, req: CreateGroupRequest) -> Result<GroupInfo, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "create-group",
            &encode_create_group_request(&req),
        )?;
        decode_group_info(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// set-group-members (request/response).
    pub fn set_group_members(&self, req: SetGroupMembersRequest) -> Result<GroupInfo, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "set-group-members",
            &encode_set_group_members_request(&req),
        )?;
        decode_group_info(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// delete-group (request/response).
    pub fn delete_group(&self, req: DeleteGroupRequest) -> Result<Ok, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "delete-group",
            &encode_delete_group_request(&req),
        )?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-satellite-tokens (request/response).
    pub fn list_satellite_tokens(
        &self,
        req: Page,
    ) -> Result<ListSatelliteTokensResponse, ClientError> {
        let csil_resp =
            self.transport
                .call("AdminService", "list-satellite-tokens", &encode_page(&req))?;
        decode_list_satellite_tokens_response(&csil_resp)
            .map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// create-node-token (request/response).
    pub fn create_node_token(
        &self,
        req: CreateNodeTokenRequest,
    ) -> Result<NodeTokenResult, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "create-node-token",
            &encode_create_node_token_request(&req),
        )?;
        decode_node_token_result(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// revoke-satellite-token (request/response).
    pub fn revoke_satellite_token(
        &self,
        req: RevokeSatelliteTokenRequest,
    ) -> Result<Ok, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "revoke-satellite-token",
            &encode_revoke_satellite_token_request(&req),
        )?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// import-track (request/response).
    pub fn import_track(&self, req: ImportTrackRequest) -> Result<ImportResult, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "import-track",
            &encode_import_track_request(&req),
        )?;
        decode_import_result(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// begin-import (request/response).
    pub fn begin_import(&self, req: BeginImportRequest) -> Result<BeginImportResult, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "begin-import",
            &encode_begin_import_request(&req),
        )?;
        decode_begin_import_result(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// import-chunk (request/response).
    pub fn import_chunk(&self, req: ImportChunkRequest) -> Result<Ok, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "import-chunk",
            &encode_import_chunk_request(&req),
        )?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// finish-import (request/response).
    pub fn finish_import(&self, req: FinishImportRequest) -> Result<ImportResult, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "finish-import",
            &encode_finish_import_request(&req),
        )?;
        decode_import_result(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// cancel-import (request/response).
    pub fn cancel_import(&self, req: CancelImportRequest) -> Result<Ok, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "cancel-import",
            &encode_cancel_import_request(&req),
        )?;
        decode_ok(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-settings (request/response).
    pub fn get_settings(&self, req: Page) -> Result<Settings, ClientError> {
        let csil_resp = self
            .transport
            .call("AdminService", "get-settings", &encode_page(&req))?;
        decode_settings(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// set-setting (request/response).
    pub fn set_setting(&self, req: SetSettingRequest) -> Result<Settings, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "set-setting",
            &encode_set_setting_request(&req),
        )?;
        decode_settings(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// resync-library (request/response).
    pub fn resync_library(&self, req: Page) -> Result<LibraryResyncStatus, ClientError> {
        let csil_resp =
            self.transport
                .call("AdminService", "resync-library", &encode_page(&req))?;
        decode_library_resync_status(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// get-resync-status (request/response).
    pub fn get_resync_status(&self, req: Page) -> Result<LibraryResyncStatus, ClientError> {
        let csil_resp =
            self.transport
                .call("AdminService", "get-resync-status", &encode_page(&req))?;
        decode_library_resync_status(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// list-content-reports (request/response).
    pub fn list_content_reports(
        &self,
        req: Page,
    ) -> Result<ListContentReportsResponse, ClientError> {
        let csil_resp =
            self.transport
                .call("AdminService", "list-content-reports", &encode_page(&req))?;
        decode_list_content_reports_response(&csil_resp)
            .map_err(|e| ClientError::Decode(e.to_string()))
    }

    /// update-content-report-status (request/response).
    pub fn update_content_report_status(
        &self,
        req: UpdateContentReportStatusRequest,
    ) -> Result<ContentReport, ClientError> {
        let csil_resp = self.transport.call(
            "AdminService",
            "update-content-report-status",
            &encode_update_content_report_status_request(&req),
        )?;
        decode_content_report(&csil_resp).map_err(|e| ClientError::Decode(e.to_string()))
    }
}

/// Typed client for the ChangeService service.
pub struct ChangeClient<T: Transport> {
    #[allow(dead_code)]
    transport: T,
}

impl<T: Transport> ChangeClient<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }

    // channel operation `watch` is not part of the RPC client
}
