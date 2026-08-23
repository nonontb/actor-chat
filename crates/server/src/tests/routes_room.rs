use super::harness::{body_str, parse_json, spawn_app};
use serde_json::json;

// ── POST /room ────────────────────────────────────────────────────────────────

#[tokio::test]
async fn create_room_returns_201_with_room_data() {
    let app = spawn_app().await;
    let token = app.register_and_login("alice", "pw").await;

    let res = app.post_auth("/room", &token, json!({ "name": "general" })).await;

    assert_eq!(res.status(), 201, "{}", body_str(&res));
    let body = parse_json(&res);
    assert_eq!(body["name"], "general");
    assert!(body["id"].as_i64().unwrap() > 0);
}

#[tokio::test]
async fn create_room_without_auth_returns_401() {
    let app = spawn_app().await;

    let res = app.post("/room", json!({ "name": "general" })).await;

    assert_eq!(res.status(), 401);
}

#[tokio::test]
async fn create_room_is_idempotent_by_name() {
    let app = spawn_app().await;
    let token = app.register_and_login("alice", "pw").await;

    let id1 = app.create_room(&token, "lobby").await;
    // Second call for the same name re-joins — must not error and must
    // return the same room id.
    let res = app.post_auth("/room", &token, json!({ "name": "lobby" })).await;
    assert_eq!(res.status(), 201, "{}", body_str(&res));
    let id2 = parse_json(&res)["id"].as_i64().unwrap();

    assert_eq!(id1, id2, "room id must be stable across duplicate joins");
}

// ── GET /rooms ────────────────────────────────────────────────────────────────

#[tokio::test]
async fn list_rooms_returns_200_with_empty_array_on_empty_db() {
    let app = spawn_app().await;
    let token = app.register_and_login("alice", "pw").await;

    let res = app.get_auth("/rooms", &token).await;

    assert_eq!(res.status(), 200, "{}", body_str(&res));
    let body = parse_json(&res);
    assert_eq!(body.as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn list_rooms_returns_all_created_rooms() {
    let app = spawn_app().await;
    let token = app.register_and_login("alice", "pw").await;

    app.create_room(&token, "general").await;
    app.create_room(&token, "random").await;

    let res = app.get_auth("/rooms", &token).await;

    assert_eq!(res.status(), 200);
    let rooms = parse_json(&res);
    assert_eq!(rooms.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn list_rooms_without_auth_returns_401() {
    let app = spawn_app().await;
    let f = app.filter();

    let res = warp::test::request()
        .method("GET")
        .path("/rooms")
        .reply(&f)
        .await;

    assert_eq!(res.status(), 401);
}

// ── GET /my-rooms ─────────────────────────────────────────────────────────────

#[tokio::test]
async fn my_rooms_returns_only_rooms_the_user_joined() {
    let app = spawn_app().await;
    let alice = app.register_and_login("alice", "pw").await;
    let bob = app.register_and_login("bob", "pw").await;

    // alice creates "alice-room", bob creates "bob-room"
    let alice_room_id = app.create_room(&alice, "alice-room").await;
    app.create_room(&bob, "bob-room").await;

    let res = app.get_auth("/my-rooms", &alice).await;

    assert_eq!(res.status(), 200, "{}", body_str(&res));
    let rooms = parse_json(&res);
    let rooms = rooms.as_array().unwrap();
    assert_eq!(rooms.len(), 1);
    assert_eq!(rooms[0]["id"].as_i64().unwrap(), alice_room_id);
}

#[tokio::test]
async fn my_rooms_returns_empty_when_user_has_not_joined_any() {
    let app = spawn_app().await;
    let alice = app.register_and_login("alice", "pw").await;
    // bob creates a room but alice never joins it
    let bob = app.register_and_login("bob", "pw").await;
    app.create_room(&bob, "bobs-room").await;

    let res = app.get_auth("/my-rooms", &alice).await;

    assert_eq!(res.status(), 200);
    assert_eq!(parse_json(&res).as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn my_rooms_without_auth_returns_401() {
    let app = spawn_app().await;
    let f = app.filter();

    let res = warp::test::request()
        .method("GET")
        .path("/my-rooms")
        .reply(&f)
        .await;

    assert_eq!(res.status(), 401);
}
