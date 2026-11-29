#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use api_server::{
    AppState,
    auth::{JwtValidator, issue_token},
    router::build,
};
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{
        Request, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE},
    },
};
use serde_json::{Value, json};
use shared_kernel::{SystemClock, TenantId, UserId};
use sqlx::PgPool;
use tower::ServiceExt;

const SECRET: &[u8] = b"integration-test-secret-that-is-32b";
const ISSUER: &str = "integration-test-issuer";
const AUDIENCE: &str = "integration-test-audience";
const JSON: &str = "application/json";

fn app(pool: PgPool) -> Router {
    build(AppState {
        pool,
        jwt: JwtValidator::new(SECRET.to_vec(), ISSUER, AUDIENCE, 30),
        clock: Arc::new(SystemClock),
        metrics: None,
    })
}

fn mint(tenant_id: TenantId) -> String {
    issue_token(
        SECRET,
        ISSUER,
        AUDIENCE,
        UserId::generate(),
        tenant_id,
        3_600,
    )
    .unwrap()
}

fn create_request(token: &str, payload: Value) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/v1/users")
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .header(CONTENT_TYPE, JSON)
        .body(Body::from(payload.to_string()))
        .unwrap()
}

fn get_request(token: &str, path: &str) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri(path)
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap()
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1_048_576).await.unwrap();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };

    (status, body)
}

#[sqlx::test(migrations = "../../migrations")]
async fn user_lifecycle_is_tenant_scoped(pool: PgPool) {
    let app = app(pool);
    let tenant_id = TenantId::generate();
    let token = mint(tenant_id);

    let (status, created) = send(
        &app,
        create_request(
            &token,
            json!({ "email": "Ada@Example.com", "display_name": "  Ada  " }),
        ),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(created["email"], "ada@example.com");
    assert_eq!(created["display_name"], "Ada");
    let user_id = created["id"].as_str().unwrap().to_owned();

    let (status, fetched) = send(&app, get_request(&token, &format!("/v1/users/{user_id}"))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(fetched["id"], user_id);

    let other_tenant = mint(TenantId::generate());
    let (status, _) = send(
        &app,
        get_request(&other_tenant, &format!("/v1/users/{user_id}")),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = send(
        &app,
        create_request(
            &token,
            json!({ "email": "ada@example.com", "display_name": "Ada" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, _) = send(
        &app,
        create_request(
            &token,
            json!({ "email": "not-an-email", "display_name": "Ada" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[sqlx::test(migrations = "../../migrations")]
async fn list_users_paginates_within_tenant(pool: PgPool) {
    let app = app(pool);
    let tenant_id = TenantId::generate();
    let token = mint(tenant_id);

    for email in ["a@example.com", "b@example.com", "c@example.com"] {
        let (status, _) = send(
            &app,
            create_request(
                &token,
                json!({ "email": email, "display_name": "Pagination User" }),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
    }

    let (status, first) = send(&app, get_request(&token, "/v1/users?limit=2")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(first["data"].as_array().unwrap().len(), 2);
    let cursor = first["next_cursor"].as_str().unwrap();

    let (status, second) = send(
        &app,
        get_request(&token, &format!("/v1/users?limit=2&cursor={cursor}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(second["data"].as_array().unwrap().len(), 1);
    assert!(second["next_cursor"].is_null());

    let (status, other) = send(&app, get_request(&mint(TenantId::generate()), "/v1/users")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(other["data"].as_array().unwrap().len(), 0);
}

#[sqlx::test(migrations = "../../migrations")]
async fn protected_routes_require_a_bearer_token(pool: PgPool) {
    let app = app(pool);
    let request = Request::builder()
        .method("POST")
        .uri("/v1/users")
        .header(CONTENT_TYPE, JSON)
        .body(Body::from(
            json!({ "email": "ada@example.com", "display_name": "Ada" }).to_string(),
        ))
        .unwrap();

    let (status, body) = send(&app, request).await;

    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "unauthorized");
}

#[sqlx::test(migrations = "../../migrations")]
async fn framework_rejections_use_the_json_error_contract(pool: PgPool) {
    let app = app(pool);
    let token = mint(TenantId::generate());

    let oversized = format!(
        r#"{{"email":"huge@example.com","display_name":"{}"}}"#,
        "x".repeat(70_000)
    );
    let request = Request::builder()
        .method("POST")
        .uri("/v1/users")
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .header(CONTENT_TYPE, JSON)
        .body(Body::from(oversized))
        .unwrap();

    let (status, body) = send(&app, request).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(body["error"]["code"], "payload_too_large");

    let (status, body) = send(&app, get_request(&token, "/does-not-exist")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "not_found");
}
