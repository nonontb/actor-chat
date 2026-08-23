/// Shared test harness — single source of truth for setup, helpers and DTOs.
///
/// Every route test module imports from here; nothing is duplicated.
use crate::error::handle_rejection;
use crate::routes::all::all_routes;
use crate::routes::chat_actor::ChatHandle;
use crate::routes::user::UserHandle;
use bytes::Bytes;
use db::sqlite::Sqlite;
use serde_json::{Value, json};
use warp::Filter;
use warp::http::Response;

// ---------------------------------------------------------------------------
// TestApp
// ---------------------------------------------------------------------------

/// Holds the actor handles alive for the duration of a test.
/// The filter is built on demand from the handles — this sidesteps
/// the unstorable `impl Filter` type.
pub struct TestApp {
    pub user_handle: UserHandle,
    pub chat_handle: ChatHandle,
}

/// Build a fully wired app backed by an isolated in-memory SQLite database.
/// Both actors share the same pool so tokens issued by the user actor are
/// immediately visible to the chat actor.
pub async fn spawn_app() -> TestApp {
    let db = Sqlite::new("sqlite::memory:")
        .await
        .expect("in-memory DB failed");

    let user_handle = UserHandle::new_with_db(db.clone()).await;
    let chat_handle = ChatHandle::new_with_db(db).await;

    TestApp { user_handle, chat_handle }
}

impl TestApp {
    /// Build the full warp filter stack. Cheap to call — filters are composed
    /// function pointers, not real I/O.
    pub fn filter(
        &self,
    ) -> impl warp::Filter<
        Extract = impl warp::Reply,
        Error = std::convert::Infallible,
    > + Clone + 'static {
        // Clone into owned locals so the returned filter is 'static
        // (does not borrow from &self).
        let uh = self.user_handle.clone();
        let ch = self.chat_handle.clone();
        all_routes(uh, ch).recover(handle_rejection)
    }

    // ── HTTP primitives ───────────────────────────────────────────────────────

    pub async fn post(&self, path: &str, body: Value) -> Response<Bytes> {
        let f = self.filter();
        warp::test::request()
            .method("POST")
            .path(path)
            .json(&body)
            .reply(&f)
            .await
    }

    pub async fn post_auth(&self, path: &str, token: &str, body: Value) -> Response<Bytes> {
        let f = self.filter();
        warp::test::request()
            .method("POST")
            .path(path)
            .header("Authorization", format!("Bearer {token}"))
            .json(&body)
            .reply(&f)
            .await
    }

    pub async fn get_auth(&self, path: &str, token: &str) -> Response<Bytes> {
        let f = self.filter();
        warp::test::request()
            .method("GET")
            .path(path)
            .header("Authorization", format!("Bearer {token}"))
            .reply(&f)
            .await
    }

    // ── Domain helpers ────────────────────────────────────────────────────────

    /// Register then immediately log in — returns the bearer token.
    pub async fn register_and_login(&self, login: &str, pwd: &str) -> String {
        let res = self
            .post(
                "/user/register",
                json!({ "user_name": login, "login": login, "pwd": pwd }),
            )
            .await;
        assert_eq!(res.status(), 200, "register failed: {}", body_str(&res));

        let res = self
            .post("/user/login", json!({ "login": login, "pwd": pwd }))
            .await;
        assert_eq!(res.status(), 200, "login failed: {}", body_str(&res));

        parse_json(&res)["Logged"]["token"].as_str().unwrap().to_owned()
    }

    /// Create a room and return its id.
    pub async fn create_room(&self, token: &str, name: &str) -> i64 {
        let res = self
            .post_auth("/room", token, json!({ "name": name }))
            .await;
        assert_eq!(res.status(), 201, "create_room failed: {}", body_str(&res));
        parse_json(&res)["id"].as_i64().unwrap()
    }
}

// ---------------------------------------------------------------------------
// Assertion helpers
// ---------------------------------------------------------------------------

/// Parse response body as a JSON Value — panics with context on failure.
pub fn parse_json(res: &Response<Bytes>) -> Value {
    serde_json::from_slice(res.body())
        .unwrap_or_else(|e| panic!("response body is not valid JSON: {e}\nbody: {}", body_str(res)))
}

/// Decode response body as a UTF-8 string.
pub fn body_str(res: &Response<Bytes>) -> String {
    String::from_utf8_lossy(res.body()).into_owned()
}
