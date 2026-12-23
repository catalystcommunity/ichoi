mod common;

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use http_body_util::BodyExt;
use ichoi::auth::local_rp::{Backend, VerifiedIdentity};
use ichoi::db::store;
use ichoi::handlers::{App, Ctx, Identity};
use libichoi::csil::services::SessionService;
use libichoi::csil::types::AuthRequest;
use linkkeys_local_rp::BrowserForm;
use tower::ServiceExt;

struct FakeBackend;

impl Backend for FakeBackend {
    fn fingerprint(&self) -> &str {
        "fake-fingerprint"
    }

    fn begin(&self, domain: &str, callback_url: &str) -> anyhow::Result<(BrowserForm, String)> {
        let pending = linkkeys_local_rp::PendingLogin {
            nonce: vec![1; 32],
            state: vec![2; 32],
            user_domain: domain.to_string(),
            callback_url: callback_url.to_string(),
            required_claims: vec!["handle".to_string()],
        };
        let form = BrowserForm {
            action: format!("https://{domain}/auth/local-rp"),
            fields: vec![("signed_request".to_string(), "signed-one".to_string())],
        };
        Ok((form, serde_json::to_string(&pending)?))
    }

    fn complete(
        &self,
        _pending_json: &str,
        encrypted_token: &str,
        arrived_url: &str,
    ) -> anyhow::Result<VerifiedIdentity> {
        anyhow::ensure!(
            arrived_url.starts_with("http://ichoi-box:4042/auth/linkkeys/local/callback?attempt=")
        );
        anyhow::ensure!(encrypted_token == "fake-token");
        Ok(VerifiedIdentity {
            user_id: "user-uuid".to_string(),
            domain: "family.example".to_string(),
            handle: "alice".to_string(),
            display_name: Some("Alice".to_string()),
        })
    }
}

fn token_post(uri: &str) -> Request<Body> {
    Request::post(uri)
        .header(header::ORIGIN, "https://idp.family.example")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("encrypted_token=fake-token"))
        .unwrap()
}

fn enabled_app() -> (App, ichoi::db::SqlitePool) {
    let mut config = common::test_config();
    config.linkkeys_local_rp = true;
    config.linkkeys_local_rp_name = Some("Test Ichoi".to_string());
    config.linkkeys_trusted_identities = vec!["alice@family.example".to_string()];
    let pool = ichoi::db::test_pool();
    ichoi::auth::local_rp::initialize_database(&pool, &config).unwrap();
    let app = App::new(pool.clone(), Arc::new(config)).with_local_rp_backend(Arc::new(FakeBackend));
    (app, pool)
}

#[test]
fn enabled_configuration_requires_name_and_accepts_optional_initial_trust() {
    let pool = ichoi::db::test_pool();
    let mut config = common::test_config();
    config.linkkeys_local_rp = true;
    assert!(ichoi::auth::local_rp::initialize_database(&pool, &config).is_err());

    config.linkkeys_local_rp_name = Some("Test Ichoi".to_string());
    assert!(ichoi::auth::local_rp::initialize_database(&pool, &config).is_ok());

    config.linkkeys_trusted_identities = vec!["https://family.example".to_string()];
    assert!(ichoi::auth::local_rp::initialize_database(&pool, &config).is_err());
}

#[test]
fn identity_is_stable_and_configured_trust_is_seeded() {
    let mut config = common::test_config();
    config.linkkeys_local_rp = true;
    config.linkkeys_local_rp_name = Some("Test Ichoi".to_string());
    config.linkkeys_trusted_identities = vec![
        "family.example".to_string(),
        "bob@friends.example".to_string(),
    ];
    let pool = ichoi::db::test_pool();
    ichoi::auth::local_rp::initialize_database(&pool, &config).unwrap();
    let first = store::active_local_rp_identity(&mut pool.get().unwrap())
        .unwrap()
        .unwrap();
    ichoi::auth::local_rp::initialize_database(&pool, &config).unwrap();
    let second = store::active_local_rp_identity(&mut pool.get().unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(first.fingerprint, second.fingerprint);
    assert_eq!(first.identity_bundle, second.identity_bundle);
    let sdk = ichoi::auth::local_rp::SdkBackend::load(&pool).unwrap();
    let (form, pending) = sdk
        .begin(
            "family.example",
            "http://ichoi-box:4042/auth/linkkeys/local/callback?attempt=test",
        )
        .unwrap();
    assert_eq!(form.action, "https://family.example/auth/local-rp");
    assert_eq!(form.fields[0].0, "signed_request");
    let pending: linkkeys_local_rp::PendingLogin = serde_json::from_str(&pending).unwrap();
    assert_eq!(pending.user_domain, "family.example");
    let mut conn = pool.get().unwrap();
    assert!(
        store::linkkeys_identity_is_trusted(&mut conn, "family.example", Some("anyone")).unwrap()
    );
    assert!(
        store::linkkeys_identity_is_trusted(&mut conn, "friends.example", Some("bob")).unwrap()
    );
    assert!(
        !store::linkkeys_identity_is_trusted(&mut conn, "friends.example", Some("alice")).unwrap()
    );

    store::upsert_account(
        &mut conn,
        &ichoi::db::models::Account {
            id: "existing@family.example".to_string(),
            handle: "old".to_string(),
            display_name: None,
            role: "admin".to_string(),
            created_at: "2020-01-01T00:00:00Z".to_string(),
        },
    )
    .unwrap();
    let refreshed = store::upsert_linkkeys_account(
        &mut conn,
        "existing@family.example",
        "new",
        Some("New Name"),
    )
    .unwrap();
    assert_eq!(refreshed.role, "admin");
    assert_eq!(refreshed.created_at, "2020-01-01T00:00:00Z");
    assert_eq!(refreshed.handle, "new");
}

#[test]
fn a_classical_identity_is_replaced_once_and_kept_inactive() {
    use diesel::prelude::*;
    use ichoi::db::schema::linkkeys_local_rp_identities as identities;

    let mut config = common::test_config();
    config.linkkeys_local_rp = true;
    config.linkkeys_local_rp_name = Some("Test Ichoi".to_string());
    let pool = ichoi::db::test_pool();
    let mut old_bundle = b"LKI1".to_vec();
    old_bundle.extend([7; 64]);
    old_bundle.extend(0u32.to_be_bytes());
    store::insert_local_rp_identity(
        &mut pool.get().unwrap(),
        &ichoi::db::models::LinkkeysLocalRpIdentity {
            fingerprint: "classical".to_string(),
            name: "Test Ichoi".to_string(),
            identity_bundle: old_bundle.clone(),
            active: 1,
            created_at: "2026-01-01T00:00:00Z".to_string(),
            expires_at: "2036-01-01T00:00:00Z".to_string(),
        },
    )
    .unwrap();

    ichoi::auth::local_rp::initialize_database(&pool, &config).unwrap();
    let active = || {
        store::active_local_rp_identity(&mut pool.get().unwrap())
            .unwrap()
            .unwrap()
    };
    let replaced = active();
    assert_ne!(replaced.fingerprint, "classical");
    ichoi::auth::local_rp::initialize_database(&pool, &config).unwrap();
    assert_eq!(active().fingerprint, replaced.fingerprint);
    assert!(ichoi::auth::local_rp::SdkBackend::load(&pool).is_ok());

    let kept: (Vec<u8>, i32) = identities::table
        .find("classical")
        .select((identities::identity_bundle, identities::active))
        .first(&mut pool.get().unwrap())
        .unwrap();
    assert_eq!(kept, (old_bundle, 0));
}

#[tokio::test]
async fn browser_flow_is_offline_single_use_and_mints_normal_session() {
    let (app, _pool) = enabled_app();
    let router = ichoi::server::http::router(app.clone(), ".".into());
    let untrusted = router
        .clone()
        .oneshot(
            Request::post("/auth/linkkeys/local/start")
                .header(header::HOST, "ichoi-box:4042")
                .header(header::ORIGIN, "http://ichoi-box:4042")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"identity":"bob@family.example"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(untrusted.status(), StatusCode::FORBIDDEN);

    let cross_origin = router
        .clone()
        .oneshot(
            Request::post("/auth/linkkeys/local/start")
                .header(header::HOST, "ichoi-box:4042")
                .header(header::ORIGIN, "http://attacker.example")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"identity":"alice@family.example"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cross_origin.status(), StatusCode::FORBIDDEN);

    let unsafe_return = router
        .clone()
        .oneshot(
            Request::post("/auth/linkkeys/local/start")
                .header(header::HOST, "ichoi-box:4042")
                .header(header::ORIGIN, "http://ichoi-box:4042")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    r#"{"identity":"alice@family.example","return_url":"https://attacker.example"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unsafe_return.status(), StatusCode::BAD_REQUEST);

    let start = router
        .clone()
        .oneshot(
            Request::post("/auth/linkkeys/local/start")
                .header(header::HOST, "ichoi-box:4042")
                .header(header::ORIGIN, "http://ichoi-box:4042")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"identity":"alice@family.example"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(start.status(), StatusCode::OK);
    let body = start.into_body().collect().await.unwrap().to_bytes();
    let response: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let redirect = response["redirect_url"].as_str().unwrap();
    let continue_uri = redirect.strip_prefix("http://ichoi-box:4042").unwrap();
    assert!(continue_uri.starts_with("/auth/linkkeys/local/continue?attempt="));
    let page = router
        .clone()
        .oneshot(Request::get(continue_uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    assert_eq!(page.headers()[header::CACHE_CONTROL], "no-store");
    let page = page.into_body().collect().await.unwrap().to_bytes();
    let page = std::str::from_utf8(&page).unwrap();
    assert!(page.contains(r#"action="https://family.example/auth/local-rp""#));
    assert!(page.contains(r#"name="signed_request" value="signed-one""#));

    let attempt = redirect.split("attempt=").nth(1).unwrap();
    let callback_uri = format!("/auth/linkkeys/local/callback?attempt={attempt}");
    let completed = router
        .clone()
        .oneshot(token_post(&callback_uri))
        .await
        .unwrap();
    assert_eq!(completed.status(), StatusCode::SEE_OTHER);
    let location = completed.headers()[header::LOCATION].to_str().unwrap();
    let code = location.split("#linkkeys_exchange=").nth(1).unwrap();

    let info = app
        .authenticate(
            &Ctx {
                identity: Identity::Anonymous,
                allow_guest: false,
            },
            AuthRequest {
                linkkeys_assertion: None,
                linkkeys_exchange_code: Some(code.to_string()),
                bootstrap_token: None,
            },
        )
        .unwrap();
    assert_eq!(info.account_id, "user-uuid@family.example");
    assert_eq!(info.handle, "alice");
    assert!(info.token.is_some());

    let replay = router
        .clone()
        .oneshot(token_post(&callback_uri))
        .await
        .unwrap();
    assert_eq!(replay.status(), StatusCode::UNAUTHORIZED);
    let spent = router
        .oneshot(Request::get(continue_uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(spent.status(), StatusCode::UNAUTHORIZED);
}
