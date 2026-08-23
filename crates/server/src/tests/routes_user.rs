use super::harness::{parse_json, spawn_app};
use serde_json::json;

// ── POST /user/register ───────────────────────────────────────────────────────

#[tokio::test]
async fn register_returns_200_with_registered_event() {
    let app = spawn_app().await;

    let res = app
        .post(
            "/user/register",
            json!({ "user_name": "Alice", "login": "alice", "pwd": "s3cr3t" }),
        )
        .await;

    assert_eq!(res.status(), 200);
    let body = parse_json(&res);
    assert_eq!(body["type"], "Registered");
    assert_eq!(body["display_name"], "Alice");
    assert_eq!(body["user_name"], "alice");
}

#[tokio::test]
async fn register_duplicate_login_returns_500() {
    let app = spawn_app().await;
    app.post(
        "/user/register",
        json!({ "user_name": "Alice", "login": "alice", "pwd": "pw" }),
    )
    .await;

    let res = app
        .post(
            "/user/register",
            json!({ "user_name": "Alice2", "login": "alice", "pwd": "pw" }),
        )
        .await;

    assert_eq!(res.status(), 500);
}

#[tokio::test]
async fn register_with_malformed_body_returns_400() {
    let app = spawn_app().await;
    let f = app.filter();

    let res = warp::test::request()
        .method("POST")
        .path("/user/register")
        .header("Content-Type", "application/json")
        .body(b"{bad json}" as &[u8])
        .reply(&f)
        .await;

    assert_eq!(res.status(), 400);
}

// ── POST /user/login ──────────────────────────────────────────────────────────

#[tokio::test]
async fn login_returns_200_with_token() {
    let app = spawn_app().await;
    app.post(
        "/user/register",
        json!({ "user_name": "Alice", "login": "alice", "pwd": "s3cr3t" }),
    )
    .await;

    let res = app
        .post("/user/login", json!({ "login": "alice", "pwd": "s3cr3t" }))
        .await;

    assert_eq!(res.status(), 200);
    let body = parse_json(&res);
    assert_eq!(body["type"], "Logged");
    assert_eq!(body["login"], "alice");
    assert!(!body["token"].as_str().unwrap().is_empty());
}

#[tokio::test]
async fn login_wrong_password_returns_401() {
    let app = spawn_app().await;
    app.post(
        "/user/register",
        json!({ "user_name": "Alice", "login": "alice", "pwd": "s3cr3t" }),
    )
    .await;

    let res = app
        .post("/user/login", json!({ "login": "alice", "pwd": "wrong" }))
        .await;

    assert_eq!(res.status(), 401);
}

#[tokio::test]
async fn login_unknown_user_returns_404() {
    let app = spawn_app().await;

    let res = app
        .post("/user/login", json!({ "login": "ghost", "pwd": "pw" }))
        .await;

    assert_eq!(res.status(), 404);
}

// ── POST /user/logout ─────────────────────────────────────────────────────────

#[tokio::test]
async fn logout_returns_200_with_valid_token() {
    let app = spawn_app().await;
    let token = app.register_and_login("alice", "s3cr3t").await;

    let res = app.post_auth("/user/logout", &token, json!({})).await;

    assert_eq!(res.status(), 200);
}

#[tokio::test]
async fn logout_then_authenticated_request_returns_401() {
    let app = spawn_app().await;
    let token = app.register_and_login("alice", "s3cr3t").await;

    app.post_auth("/user/logout", &token, json!({})).await;

    // Token is now invalid — any auth-guarded route must reject it
    let res = app.get_auth("/rooms", &token).await;
    assert_eq!(res.status(), 401);
}

#[tokio::test]
async fn logout_without_token_returns_401() {
    let app = spawn_app().await;
    let f = app.filter();

    let res = warp::test::request()
        .method("POST")
        .path("/user/logout")
        .reply(&f)
        .await;

    assert_eq!(res.status(), 401);
}

// ── with_auth filter ──────────────────────────────────────────────────────────

#[tokio::test]
async fn auth_with_malformed_header_returns_401() {
    let app = spawn_app().await;
    let f = app.filter();

    let res = warp::test::request()
        .method("GET")
        .path("/rooms")
        .header("Authorization", "bad-token")
        .reply(&f)
        .await;

    assert_eq!(res.status(), 401);
}

#[tokio::test]
async fn auth_with_expired_token_returns_401() {
    let app = spawn_app().await;
    let f = app.filter();

    let res = warp::test::request()
        .method("GET")
        .path("/rooms")
        .header(
            "Authorization",
            "Bearer 00000000-0000-0000-0000-000000000000",
        )
        .reply(&f)
        .await;

    assert_eq!(res.status(), 401);
}
