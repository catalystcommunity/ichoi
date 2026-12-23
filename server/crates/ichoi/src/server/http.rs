//! The HTTP surface (§4): serve the SPA assets and accept the WebSocket upgrade that carries
//! the CSIL surface. Nothing else — no REST, no media over HTTP. Plain HTTP by default;
//! browser TLS is proxy-fronted (§4.2).

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Form, Query, State};
use axum::http::{header, HeaderMap, StatusCode, Uri};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;
use tower_http::services::{ServeDir, ServeFile};

use crate::handlers::{App, Ctx, Identity};
use crate::server::media_http;
use crate::transport;

static CONN_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
pub struct AppState {
    pub app: App,
    pub release_version: String,
}

pub fn router(app: App, web_dir: PathBuf) -> Router {
    let local_rp_enabled = app.config.linkkeys_local_rp;
    let regular_rp_enabled = app.config.linkkeys_rp;
    let state = AppState {
        app,
        release_version: release_version(&web_dir),
    };
    // Serve static files; for any unmatched path (a client-side route like /jukebox), fall
    // back to index.html so the SPA router handles it instead of 404ing (deep links, refresh).
    let index = web_dir.join("index.html");
    let assets = ServeDir::new(web_dir)
        .append_index_html_on_directories(true)
        .fallback(ServeFile::new(index));
    let router = Router::new()
        .route("/healthz", get(healthz))
        .route("/status", get(status))
        .route("/api/auth", get(auth_status))
        .route(
            "/api/session",
            post(set_session_cookie).delete(clear_session_cookie),
        )
        .route("/ws", get(ws_upgrade))
        .route("/media/:track_id", get(media_http::stream_media))
        .route("/api/playlists/from-queue", post(save_queue_playlist))
        .fallback_service(assets);
    let router = if local_rp_enabled {
        router
            .route("/auth/linkkeys/local/start", post(local_rp_start))
            .route("/auth/linkkeys/local/continue", get(linkkeys_continue))
            .route(
                "/auth/linkkeys/local/callback",
                get(local_rp_callback_get).post(local_rp_callback_post),
            )
    } else {
        router
    };
    let router = if regular_rp_enabled {
        router
            .route("/auth/linkkeys/start", post(regular_rp_start))
            .route("/auth/linkkeys/continue", get(linkkeys_continue))
            .route(
                "/auth/linkkeys/callback",
                get(regular_rp_callback_get).post(regular_rp_callback_post),
            )
    } else {
        router
    };
    router.with_state(state)
}

async fn healthz() -> &'static str {
    "ok"
}

fn release_version(web_dir: &std::path::Path) -> String {
    let package = crate::version();
    let mut files = walkdir::WalkDir::new(web_dir)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| entry.into_path())
        .collect::<Vec<_>>();
    files.sort();
    if files.is_empty() {
        return package.to_owned();
    }
    let mut hasher = Sha256::new();
    for path in files {
        if let Ok(relative) = path.strip_prefix(web_dir) {
            hasher.update(relative.as_os_str().as_encoded_bytes());
        }
        let Ok(contents) = std::fs::read(path) else {
            return package.to_owned();
        };
        hasher.update(contents);
    }
    let digest = hasher.finalize();
    format!("{package}+web.{}", hex::encode(&digest[..8]))
}

async fn status(State(s): State<AppState>) -> impl IntoResponse {
    let release_version = s.release_version.clone();
    let fallback_version = release_version.clone();
    let value = tokio::task::spawn_blocking(move || {
        let mut conn = match s.app.pool.get() {
            Ok(c) => c,
            Err(_) => return serde_json::json!({
                "service": "ichoi",
                "status": "degraded",
                "version": release_version,
            }),
        };
        serde_json::json!({
            "service": "ichoi",
            "status": "ok",
            "version": release_version,
            "role": if matches!(s.app.config.role, crate::config::Role::Core) { "core" } else { "satellite" },
            "tracks": crate::db::store::count_tracks(&mut conn).unwrap_or(0),
            "albums": crate::db::store::count_all_albums(&mut conn).unwrap_or(0),
            "audio_outputs": crate::audio::state_label(),
        })
    })
    .await
    .unwrap_or_else(|_| serde_json::json!({
        "service": "ichoi",
        "status": "degraded",
        "version": fallback_version,
    }));
    ([(header::CACHE_CONTROL, "no-store")], Json(value))
}

fn client_address(
    app: &App,
    headers: &HeaderMap,
    connect: Option<ConnectInfo<SocketAddr>>,
) -> IpAddr {
    let peer = connect
        .map(|ConnectInfo(address)| address.ip())
        .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
    if !app.config.trusts_proxy(peer) {
        return peer;
    }
    headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        // The trusted immediate proxy appends the address it observed. Reading
        // from the right prevents a client-supplied leading value from turning
        // a public request into a LAN guest.
        .and_then(|value| value.split(',').next_back())
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(peer)
}

fn access_mode_name(mode: crate::config::AccessMode) -> &'static str {
    match mode {
        crate::config::AccessMode::Open => "open",
        crate::config::AccessMode::LanGuests => "lan-guests",
        crate::config::AccessMode::LoginRequired => "login-required",
    }
}

async fn auth_status(
    State(s): State<AppState>,
    headers: HeaderMap,
    connect: Option<ConnectInfo<SocketAddr>>,
) -> impl IntoResponse {
    let guest_allowed = s
        .app
        .config
        .guest_allowed_from(client_address(&s.app, &headers, connect));
    Json(serde_json::json!({
        "access_mode": access_mode_name(s.app.config.access_mode),
        "guest_allowed": guest_allowed,
        "local_rp": s.app.local_rp.as_ref().map(|backend| serde_json::json!({
            "name": s.app.config.linkkeys_local_rp_name,
            "fingerprint": backend.fingerprint(),
            "start_url": "/auth/linkkeys/local/start",
        })),
        "regular_rp": s.app.regular_rp.as_ref().map(|_| serde_json::json!({
            "domain": s.app.config.linkkeys_rp_domain,
            "start_url": "/auth/linkkeys/start",
        })),
    }))
}

async fn set_session_cookie(State(s): State<AppState>, headers: HeaderMap) -> Response {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let Some(token) = token else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let mut conn = match s.app.pool.get() {
        Ok(conn) => conn,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    match crate::db::store::account_for_token(&mut conn, &crate::auth::sha256_hex(token)) {
        Ok(Some(_)) => {
            let max_age = s.app.config.session_lifetime_hours * 3_600;
            (
                StatusCode::NO_CONTENT,
                [(
                    header::SET_COOKIE,
                    format!(
                        "__Host-ichoi_session={token}; Path=/; Max-Age={max_age}; HttpOnly; Secure; SameSite=Strict"
                    ),
                )],
            )
                .into_response()
        }
        Ok(None) => StatusCode::UNAUTHORIZED.into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn clear_session_cookie() -> impl IntoResponse {
    (
        StatusCode::NO_CONTENT,
        [(
            header::SET_COOKIE,
            "__Host-ichoi_session=; Path=/; Max-Age=0; HttpOnly; Secure; SameSite=Strict",
        )],
    )
}

pub(crate) fn request_has_session(app: &App, headers: &HeaderMap) -> bool {
    request_account(app, headers).is_some()
}

fn request_account(app: &App, headers: &HeaderMap) -> Option<crate::db::models::Account> {
    let cookie_token = headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .and_then(|cookies| {
            cookies.split(';').find_map(|cookie| {
                cookie
                    .trim()
                    .strip_prefix("__Host-ichoi_session=")
                    .filter(|token| !token.is_empty())
            })
        });
    let bearer_token = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|token| !token.is_empty());
    let token = cookie_token.or(bearer_token)?;
    app.pool.get().ok().and_then(|mut conn| {
        crate::db::store::account_for_token(&mut conn, &crate::auth::sha256_hex(token))
            .ok()
            .flatten()
    })
}

pub(crate) fn request_allowed(
    app: &App,
    headers: &HeaderMap,
    connect: Option<ConnectInfo<SocketAddr>>,
) -> bool {
    request_has_session(app, headers)
        || app
            .config
            .guest_allowed_from(client_address(app, headers, connect))
}

#[derive(Debug, Deserialize)]
struct LocalRpStartRequest {
    identity: String,
    #[serde(default)]
    return_url: Option<String>,
}

#[derive(Debug, Serialize)]
struct LocalRpStartResponse {
    redirect_url: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredLinkKeysAttempt {
    pending_login: String,
    #[serde(default)]
    return_url: Option<String>,
    /// The form that `linkkeys_continue` posts to the identity provider.
    form_action: String,
    form_fields: Vec<(String, String)>,
}

fn native_return_url(value: Option<String>) -> Result<Option<String>, (StatusCode, &'static str)> {
    match value {
        None => Ok(None),
        Some(value) if value == "ichoi://linkkeys" => Ok(Some(value)),
        Some(_) => Err((StatusCode::BAD_REQUEST, "invalid native return URL")),
    }
}

fn store_linkkeys_attempt(
    pending_login: String,
    return_url: Option<String>,
    form: linkkeys_local_rp::BrowserForm,
) -> String {
    serde_json::to_string(&StoredLinkKeysAttempt {
        pending_login,
        return_url,
        form_action: form.action,
        form_fields: form.fields,
    })
    .expect("LinkKeys attempt wrapper is serializable")
}

/// Send the browser to the identity provider. A post-quantum login request is too long for a
/// URL, so clients open this page and it posts the request as a form.
async fn linkkeys_continue(
    State(s): State<AppState>,
    Query(query): Query<LinkKeysAttemptQuery>,
) -> Response {
    let mut conn = match s.app.pool.get() {
        Ok(value) => value,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let attempt = match crate::db::store::find_linkkeys_attempt(
        &mut conn,
        &crate::auth::sha256_hex(&query.attempt),
    ) {
        Ok(Some(value)) if !crate::auth::local_rp::is_expired(&value.expires_at) => value,
        Ok(_) => {
            return (StatusCode::UNAUTHORIZED, "invalid or expired login attempt").into_response()
        }
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let Ok(stored) = serde_json::from_str::<StoredLinkKeysAttempt>(&attempt.pending_login) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let form = linkkeys_local_rp::BrowserForm {
        action: stored.form_action,
        fields: stored.form_fields,
    };
    (
        [
            (header::CACHE_CONTROL, "no-store"),
            // The page URL holds the attempt token.
            (header::REFERRER_POLICY, "strict-origin"),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; script-src 'unsafe-inline'; base-uri 'none'; frame-ancestors 'none'",
            ),
        ],
        Html(form.auto_submit_html()),
    )
        .into_response()
}

async fn local_rp_start(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<LocalRpStartRequest>,
) -> impl IntoResponse {
    let Some(backend) = s.app.local_rp.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let selector = match crate::auth::local_rp::parse_selector(&req.identity) {
        Ok(value) => value,
        Err(e) => return (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    };
    let return_url = match native_return_url(req.return_url) {
        Ok(value) => value,
        Err(error) => return error.into_response(),
    };
    let origin = match validated_origin(&headers) {
        Ok(value) => value,
        Err(error) => return error.into_response(),
    };
    let mut conn = match s.app.pool.get() {
        Ok(value) => value,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let selector_is_trusted = match crate::db::store::linkkeys_identity_is_trusted(
        &mut conn,
        &selector.domain,
        selector.handle.as_deref(),
    ) {
        Ok(value) => value,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    if !selector_is_trusted && !s.app.config.trusts_linkkeys_user_domain(&selector.domain) {
        return (StatusCode::FORBIDDEN, "LinkKeys identity is not trusted").into_response();
    }
    drop(conn);

    let attempt = crate::auth::mint_token();
    let callback_url = format!(
        "{origin}/auth/linkkeys/local/callback?attempt={}",
        attempt.token
    );
    let redirect_url = format!(
        "{origin}/auth/linkkeys/local/continue?attempt={}",
        attempt.token
    );
    let domain = selector.domain.clone();
    let callback = callback_url.clone();
    let begun = tokio::task::spawn_blocking(move || backend.begin(&domain, &callback)).await;
    let (form, pending_login) = match begun {
        Ok(Ok(value)) => value,
        Ok(Err(e)) => return (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let now = chrono::Utc::now();
    let row = crate::db::models::LinkkeysLoginAttempt {
        attempt_sha256: attempt.sha256_hex,
        pending_login: store_linkkeys_attempt(pending_login, return_url, form),
        expected_handle: selector.handle,
        created_at: now.to_rfc3339(),
        expires_at: (now + chrono::Duration::minutes(5)).to_rfc3339(),
    };
    let mut conn = match s.app.pool.get() {
        Ok(value) => value,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    if crate::db::store::purge_expired_linkkeys_state(&mut conn, &now.to_rfc3339()).is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    if crate::db::store::create_linkkeys_attempt(&mut conn, &row).is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    (StatusCode::OK, Json(LocalRpStartResponse { redirect_url })).into_response()
}

#[derive(Debug, Deserialize)]
struct LinkKeysAttemptQuery {
    attempt: String,
}

#[derive(Debug, Deserialize)]
struct LinkKeysTokenForm {
    encrypted_token: String,
}

/// The query form of the callback, which an identity provider can still use for a small token.
#[derive(Debug, Deserialize)]
struct LinkKeysCallbackQuery {
    attempt: String,
    encrypted_token: String,
}

async fn local_rp_callback_get(
    State(s): State<AppState>,
    Query(query): Query<LinkKeysCallbackQuery>,
) -> Response {
    local_rp_callback(s, query).await
}

async fn local_rp_callback_post(
    State(s): State<AppState>,
    Query(query): Query<LinkKeysAttemptQuery>,
    Form(form): Form<LinkKeysTokenForm>,
) -> Response {
    let query = LinkKeysCallbackQuery {
        attempt: query.attempt,
        encrypted_token: form.encrypted_token,
    };
    local_rp_callback(s, query).await
}

async fn local_rp_callback(s: AppState, query: LinkKeysCallbackQuery) -> Response {
    let Some(backend) = s.app.local_rp.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut conn = match s.app.pool.get() {
        Ok(value) => value,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let attempt = match crate::db::store::consume_linkkeys_attempt(
        &mut conn,
        &crate::auth::sha256_hex(&query.attempt),
    ) {
        Ok(Some(value)) if !crate::auth::local_rp::is_expired(&value.expires_at) => value,
        Ok(_) => {
            return (StatusCode::UNAUTHORIZED, "invalid or expired login attempt").into_response()
        }
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    drop(conn);
    let Ok(stored) = serde_json::from_str::<StoredLinkKeysAttempt>(&attempt.pending_login) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let (pending_login, return_url) = (stored.pending_login, stored.return_url);
    let callback_url = serde_json::from_str::<linkkeys_local_rp::PendingLogin>(&pending_login)
        .map(|pending| pending.callback_url);
    let callback_url = match callback_url {
        Ok(value) => value,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let pending = pending_login;
    let encrypted = query.encrypted_token.clone();
    let completed =
        tokio::task::spawn_blocking(move || backend.complete(&pending, &encrypted, &callback_url))
            .await;
    let verified = match completed {
        Ok(Ok(value)) => value,
        Ok(Err(e)) => return (StatusCode::UNAUTHORIZED, e.to_string()).into_response(),
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    finish_linkkeys_login(&s.app, verified, return_url.as_deref())
}

async fn regular_rp_start(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<LocalRpStartRequest>,
) -> Response {
    let Some(backend) = s.app.regular_rp.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let selector = match crate::auth::local_rp::parse_selector(&req.identity) {
        Ok(value) => value,
        Err(e) => return (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
    };
    let return_url = match native_return_url(req.return_url) {
        Ok(value) => value,
        Err(error) => return error.into_response(),
    };
    if let Err(error) = validated_origin(&headers) {
        return error.into_response();
    }
    let mut conn = match s.app.pool.get() {
        Ok(value) => value,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let selector_is_trusted = match crate::db::store::linkkeys_identity_is_trusted(
        &mut conn,
        &selector.domain,
        selector.handle.as_deref(),
    ) {
        Ok(value) => value,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    if !selector_is_trusted && !s.app.config.trusts_linkkeys_user_domain(&selector.domain) {
        return (StatusCode::FORBIDDEN, "LinkKeys identity is not trusted").into_response();
    }
    drop(conn);

    let attempt = crate::auth::mint_token();
    let public_url = s
        .app
        .config
        .public_url
        .as_deref()
        .expect("validated regular RP public URL")
        .trim_end_matches('/');
    let callback_url = format!(
        "{public_url}/auth/linkkeys/callback?attempt={}",
        attempt.token
    );
    let redirect_url = format!(
        "{public_url}/auth/linkkeys/continue?attempt={}",
        attempt.token
    );
    let domain = selector.domain.clone();
    let handle = selector.handle.clone();
    let callback = callback_url.clone();
    let begun =
        tokio::task::spawn_blocking(move || backend.begin(&domain, handle.as_deref(), &callback))
            .await;
    let (form, pending_login) = match begun {
        Ok(Ok(value)) => value,
        Ok(Err(e)) => return (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let now = chrono::Utc::now();
    let row = crate::db::models::LinkkeysLoginAttempt {
        attempt_sha256: attempt.sha256_hex,
        pending_login: store_linkkeys_attempt(pending_login, return_url, form),
        expected_handle: selector.handle,
        created_at: now.to_rfc3339(),
        expires_at: (now + chrono::Duration::minutes(5)).to_rfc3339(),
    };
    let mut conn = match s.app.pool.get() {
        Ok(value) => value,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    if crate::db::store::purge_expired_linkkeys_state(&mut conn, &now.to_rfc3339()).is_err()
        || crate::db::store::create_linkkeys_attempt(&mut conn, &row).is_err()
    {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    (StatusCode::OK, Json(LocalRpStartResponse { redirect_url })).into_response()
}

async fn regular_rp_callback_get(
    State(s): State<AppState>,
    Query(query): Query<LinkKeysCallbackQuery>,
) -> Response {
    regular_rp_callback(s, query).await
}

async fn regular_rp_callback_post(
    State(s): State<AppState>,
    Query(query): Query<LinkKeysAttemptQuery>,
    Form(form): Form<LinkKeysTokenForm>,
) -> Response {
    let query = LinkKeysCallbackQuery {
        attempt: query.attempt,
        encrypted_token: form.encrypted_token,
    };
    regular_rp_callback(s, query).await
}

async fn regular_rp_callback(s: AppState, query: LinkKeysCallbackQuery) -> Response {
    let Some(backend) = s.app.regular_rp.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut conn = match s.app.pool.get() {
        Ok(value) => value,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let attempt = match crate::db::store::consume_linkkeys_attempt(
        &mut conn,
        &crate::auth::sha256_hex(&query.attempt),
    ) {
        Ok(Some(value)) if !crate::auth::local_rp::is_expired(&value.expires_at) => value,
        Ok(_) => {
            return (StatusCode::UNAUTHORIZED, "invalid or expired login attempt").into_response()
        }
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    drop(conn);

    let Ok(stored) = serde_json::from_str::<StoredLinkKeysAttempt>(&attempt.pending_login) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let (pending, return_url) = (stored.pending_login, stored.return_url);
    let encrypted = query.encrypted_token.clone();
    let completed =
        tokio::task::spawn_blocking(move || backend.complete(&pending, &encrypted)).await;
    let verified = match completed {
        Ok(Ok(value)) => value,
        Ok(Err(e)) => return (StatusCode::UNAUTHORIZED, e.to_string()).into_response(),
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    finish_linkkeys_login(&s.app, verified, return_url.as_deref())
}

fn finish_linkkeys_login(
    app: &App,
    verified: crate::auth::local_rp::VerifiedIdentity,
    return_url: Option<&str>,
) -> Response {
    let mut conn = match app.pool.get() {
        Ok(value) => value,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    // The prefix entered at login is an IDP user hint, not an authorization
    // fact. A LinkKeys username may legitimately differ from its public
    // `handle` claim (for example `tod` versus `todpunk`). Admission below is
    // therefore based only on the cryptographically verified domain/handle.
    let selector_is_trusted = match crate::db::store::linkkeys_identity_is_trusted(
        &mut conn,
        &verified.domain,
        Some(&verified.handle),
    ) {
        Ok(value) => value,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    if !selector_is_trusted
        && !app
            .config
            .trusts_linkkeys_user_id(&verified.user_id, &verified.domain)
    {
        return (
            StatusCode::FORBIDDEN,
            "verified LinkKeys identity is not trusted",
        )
            .into_response();
    }
    let account_id = format!("{}@{}", verified.user_id, verified.domain);
    let first_account = match crate::db::store::count_accounts(&mut conn) {
        Ok(count) => count == 0,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    if crate::db::store::upsert_linkkeys_account(
        &mut conn,
        &account_id,
        &verified.handle,
        verified.display_name.as_deref(),
    )
    .is_err()
    {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    if first_account && crate::db::store::set_role(&mut conn, &account_id, "admin").is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let exchange = crate::auth::mint_token();
    let now = chrono::Utc::now();
    let row = crate::db::models::LinkkeysLoginExchange {
        code_sha256: exchange.sha256_hex,
        account_id,
        created_at: now.to_rfc3339(),
        expires_at: (now + chrono::Duration::minutes(2)).to_rfc3339(),
    };
    if crate::db::store::create_linkkeys_exchange(&mut conn, &row).is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let destination = return_url.unwrap_or("/");
    Redirect::to(&format!(
        "{destination}#linkkeys_exchange={}",
        exchange.token
    ))
    .into_response()
}

fn validated_origin(headers: &HeaderMap) -> Result<String, (StatusCode, &'static str)> {
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .ok_or((StatusCode::FORBIDDEN, "same-origin login required"))?;
    let uri: Uri = origin
        .parse()
        .map_err(|_| (StatusCode::BAD_REQUEST, "invalid Origin header"))?;
    if !matches!(uri.scheme_str(), Some("http") | Some("https")) || uri.path() != "/" {
        return Err((StatusCode::BAD_REQUEST, "invalid Origin header"));
    }
    let origin_authority = uri
        .authority()
        .map(|value| value.as_str())
        .ok_or((StatusCode::BAD_REQUEST, "invalid Origin header"))?;
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .ok_or((StatusCode::BAD_REQUEST, "missing Host header"))?;
    if origin_authority != host {
        return Err((StatusCode::FORBIDDEN, "Origin does not match Host"));
    }
    Ok(origin.trim_end_matches('/').to_string())
}

#[derive(Debug, Deserialize)]
struct SaveQueuePlaylistRequest {
    name: String,
    track_ids: Vec<String>,
    #[serde(default)]
    visibility: Option<String>,
}

#[derive(Debug, Serialize)]
struct SaveQueuePlaylistResponse {
    id: String,
    name: String,
    root_relative_path: String,
    visibility: String,
    entry_count: usize,
}

async fn save_queue_playlist(
    State(s): State<AppState>,
    headers: HeaderMap,
    connect: Option<ConnectInfo<SocketAddr>>,
    Json(req): Json<SaveQueuePlaylistRequest>,
) -> impl IntoResponse {
    let account = request_account(&s.app, &headers);
    let guest_allowed = s
        .app
        .config
        .guest_allowed_from(client_address(&s.app, &headers, connect));
    let result = tokio::task::spawn_blocking(move || {
        save_queue_playlist_sync(&s.app, req, account, guest_allowed)
    })
    .await;
    match result {
        Ok(Ok(saved)) => (StatusCode::OK, Json(saved)).into_response(),
        Ok(Err((status, message))) => (status, message).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("internal: {e}")).into_response(),
    }
}

fn save_queue_playlist_sync(
    app: &App,
    req: SaveQueuePlaylistRequest,
    account: Option<crate::db::models::Account>,
    guest_allowed: bool,
) -> Result<SaveQueuePlaylistResponse, (StatusCode, String)> {
    let name = req.name.trim();
    if name.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "playlist name is required".to_string(),
        ));
    }
    if req.track_ids.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "queue is empty".to_string()));
    }
    let mut conn = app
        .pool
        .get()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("internal: {e}")))?;
    if req
        .visibility
        .as_deref()
        .is_some_and(|value| value != "private" && value != "public")
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "visibility must be private or public".to_string(),
        ));
    }
    let (owner, is_admin) = match account {
        Some(account) => {
            let is_admin = account.role == "admin";
            (Some(account.id), is_admin)
        }
        None if guest_allowed => {
            if !app.config.zero_account_guest_access {
                return Err((StatusCode::UNAUTHORIZED, "sign in required".to_string()));
            }
            let count = crate::db::store::count_accounts(&mut conn)
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("internal: {e}")))?;
            if count != 0 {
                return Err((StatusCode::UNAUTHORIZED, "sign in required".to_string()));
            }
            (None, false)
        }
        None => return Err((StatusCode::UNAUTHORIZED, "sign in required".to_string())),
    };
    let root = app.config.music_dir.as_ref().ok_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "no music directory configured".to_string(),
        )
    })?;
    let visibility = match (owner.is_some(), is_admin, req.visibility.as_deref()) {
        (false, _, _) => "public",
        (true, true, Some("private")) => "private",
        (true, true, _) => "public",
        (true, false, Some("public")) => {
            return Err((
                StatusCode::FORBIDDEN,
                "administrator role required to publish a public playlist".to_string(),
            ));
        }
        (true, false, _) => "private",
    }
    .to_string();

    let mut entries = Vec::new();
    for id in &req.track_ids {
        let track = crate::db::store::get_track(&mut conn, id)
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("internal: {e}")))?
            .ok_or_else(|| (StatusCode::BAD_REQUEST, format!("track not found: {id}")))?;
        entries.push(track.root_relative_path);
    }

    let dir = root.join("playlists");
    std::fs::create_dir_all(&dir).map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("creating playlists dir: {e}"),
        )
    })?;
    let filename = unique_playlist_filename(&dir, name);
    let root_relative_path = format!("playlists/{filename}");
    let full_path = root.join(&root_relative_path);
    std::fs::write(&full_path, libichoi::m3u::write(&entries)).map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("writing playlist: {e}"),
        )
    })?;

    let id = format!("playlist:{}", root_relative_path);
    crate::db::store::upsert_playlist(
        &mut conn,
        &crate::db::models::Playlist {
            id: id.clone(),
            name: name.to_string(),
            owner,
            root_relative_path: root_relative_path.clone(),
            visibility: visibility.clone(),
        },
    )
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("internal: {e}")))?;

    Ok(SaveQueuePlaylistResponse {
        id,
        name: name.to_string(),
        root_relative_path,
        visibility,
        entry_count: entries.len(),
    })
}

fn unique_playlist_filename(dir: &std::path::Path, name: &str) -> String {
    let slug = playlist_slug(name);
    let mut candidate = format!("{slug}.m3u");
    let mut n = 2;
    while dir.join(&candidate).exists() {
        candidate = format!("{slug}-{n}.m3u");
        n += 1;
    }
    candidate
}

fn playlist_slug(name: &str) -> String {
    let slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else if c == '-' || c == '_' || c.is_whitespace() {
                '-'
            } else {
                '\0'
            }
        })
        .filter(|c| *c != '\0')
        .collect();
    let collapsed = slug
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if collapsed.is_empty() {
        "queue".to_string()
    } else {
        collapsed
    }
}

async fn ws_upgrade(
    ws: WebSocketUpgrade,
    State(s): State<AppState>,
    headers: HeaderMap,
    connect: Option<ConnectInfo<SocketAddr>>,
) -> impl IntoResponse {
    let allow_guest = s
        .app
        .config
        .guest_allowed_from(client_address(&s.app, &headers, connect));
    // Federation uses 16 MiB chunks. Leave room for the CSIL and CBOR envelopes.
    ws.max_message_size(20 * 1024 * 1024)
        .max_frame_size(20 * 1024 * 1024)
        .on_upgrade(move |socket| ws_conn(socket, s.app, allow_guest))
}

async fn ws_conn(mut socket: WebSocket, app: App, allow_guest: bool) {
    // Connection identity, resolved from the `$hello` auth token (login-less → guest).
    let mut ident = Identity::Anonymous;
    let conn_id = CONN_ID.fetch_add(1, Ordering::Relaxed);
    log::info!("WebSocket session started: connection={conn_id} guest_allowed={allow_guest}");
    // Outbound channel for server-pushed frames (live player-state fan-out).
    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
    // Periodic ping keeps the socket alive through NAT/idle timeouts (the browser answers
    // automatically); without it a backgrounded phone would silently drop the connection.
    let mut keepalive = tokio::time::interval(Duration::from_secs(20));
    keepalive.tick().await;

    loop {
        tokio::select! {
            incoming = socket.recv() => {
                let Some(Ok(msg)) = incoming else { break };
                match msg {
                    Message::Binary(bytes) => {
                        let app2 = app.clone();
                        let id2 = ident.clone();
                        let (new_ident, mut reply, effects) = tokio::task::spawn_blocking(move || {
                            transport::handle_events_frame(&app2, id2, allow_guest, &bytes)
                        })
                        .await
                        .unwrap_or((Identity::Anonymous, None, transport::FrameEffects::default()));
                        ident = new_ident;
                        if let Some((ref player_id, active)) = effects.player_subscription {
                            if active {
                                app.subs.subscribe(player_id.clone(), conn_id, tx.clone());
                                log::info!(
                                    "WebSocket player subscription attached: connection={conn_id} player={player_id}"
                                );
                                reply = transport::player_subscription_snapshot(
                                    &app,
                                    &ident,
                                    player_id,
                                )
                                .or(reply);
                            } else {
                                app.subs.unsubscribe(player_id, conn_id);
                                log::info!(
                                    "WebSocket player subscription detached: connection={conn_id} player={player_id}"
                                );
                            }
                        }
                        if let Some(player_id) = effects.attach {
                            log::info!(
                                "WebSocket browser output attached: connection={conn_id} player={player_id}"
                            );
                            // This connection is now the device's speaker; it shows up as a live
                            // device and, via subscribe, drives its audio.
                            if app.presence.attach(player_id, conn_id) {
                                app.changes.publish(libichoi::csil::types::ChangeTopic::Players);
                            }
                        }
                        if let Some(player_id) = effects.node_session {
                            log::info!(
                                "WebSocket node output attached: connection={conn_id} player={player_id}"
                            );
                            if app.nodes.subscribe(player_id.clone(), conn_id, tx.clone()) {
                                app.changes.publish(libichoi::csil::types::ChangeTopic::Players);
                                let _ = app.reconcile_player_output(&player_id);
                            }
                        }
                        if let Some(active) = effects.watch_changes {
                            if active {
                                app.changes.subscribe(conn_id, tx.clone());
                            } else {
                                app.changes.unsubscribe(conn_id);
                            }
                        }
                        if let Some(frame) = reply {
                            if socket.send(Message::Binary(frame)).await.is_err() {
                                break;
                            }
                        }
                    }
                    // Debugging convenience: text JSON envelopes (guest identity).
                    Message::Text(text) => {
                        let app2 = app.clone();
                        let ctx = Ctx {
                            identity: ident.clone(),
                            allow_guest,
                        };
                        let reply = tokio::task::spawn_blocking(move || {
                            transport::handle_json(&app2, &ctx, &text)
                        })
                        .await
                        .unwrap_or_else(|_| "{\"id\":0,\"status\":500}".to_string());
                        if socket.send(Message::Text(reply)).await.is_err() {
                            break;
                        }
                    }
                    Message::Close(_) => break,
                    _ => {}
                }
            }
            Some(frame) = rx.recv() => {
                if socket.send(Message::Binary(frame)).await.is_err() {
                    break;
                }
            }
            _ = keepalive.tick() => {
                if socket.send(Message::Ping(Vec::new())).await.is_err() {
                    break;
                }
            }
        }
    }
    app.subs.unsubscribe_conn(conn_id);
    let players_changed = app.presence.detach_conn(conn_id) | app.nodes.unsubscribe_conn(conn_id);
    app.changes.unsubscribe(conn_id);
    if players_changed {
        app.changes
            .publish(libichoi::csil::types::ChangeTopic::Players);
    }
    log::info!("WebSocket session ended: connection={conn_id}");
}
