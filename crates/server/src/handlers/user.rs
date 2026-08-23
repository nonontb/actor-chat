use crate::error::ActorError;
use crate::password::{hash_password, verify_password};
use db::member::RoomMemberRepository;
use db::session::SessionRepository;
use db::user::UserRepository;
use model::user::{UserEvent, ValidSession};

// ---------------------------------------------------------------------------
// Pure handler functions — zero warp / zero mpsc dependencies
// ---------------------------------------------------------------------------

pub async fn register(
    db: &(impl UserRepository + Sync),
    display_name: String,
    login: String,
    pwd: String,
) -> Result<UserEvent, ActorError> {
    let hashed = hash_password(&pwd)?;
    let display_name = if display_name.is_empty() {
        login.clone()
    } else {
        display_name
    };
    let user = db
        .create_user(&display_name, &login, &hashed)
        .await
        .map_err(ActorError::from)?;
    Ok(UserEvent::Registered {
        display_name: user.display_name,
        user_name: user.login,
    })
}

pub async fn login(
    db: &(impl UserRepository + SessionRepository + Sync),
    login: String,
    pwd: String,
) -> Result<UserEvent, ActorError> {
    let user = db.find_by_login(&login).await.map_err(ActorError::from)?;
    if !verify_password(&user.password, &pwd).map_err(ActorError::from)? {
        return Err(ActorError::InvalidCredentials);
    }
    let session = db
        .create_session(&login)
        .await
        .map_err(ActorError::from)?;
    Ok(UserEvent::Logged {
        login: session.login,
        token: session.token,
    })
}

pub async fn validate_token(
    db: &(impl SessionRepository + Sync),
    token: String,
) -> Result<ValidSession, ActorError> {
    db.has_active_session(&token)
        .await
        .map_err(ActorError::from)?
        .map(|s| ValidSession {
            session_id: s.id,
            login: s.login,
            token: s.token,
        })
        .ok_or(ActorError::NotAuthorized(token))
}

pub async fn logout(
    db: &(impl SessionRepository + RoomMemberRepository + Sync),
    session_id: i64,
    login: &str,
) -> Result<(), ActorError> {
    // Stamp last_seen_at for all rooms before invalidating the session,
    // so reconnect() won't replay messages the user already saw.
    db.update_last_seen_all(login)
        .await
        .map_err(ActorError::from)?;

    db.delete_session(session_id)
        .await
        .map(|_| ())
        .map_err(ActorError::from)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use db::sqlite::Sqlite;
    use model::user::UserEvent;

    async fn db() -> Sqlite {
        Sqlite::new("sqlite::memory:")
            .await
            .expect("in-memory DB setup failed")
    }

    // helper: register alice then return the token from login
    async fn registered_session(db: &Sqlite) -> (i64, String) {
        register(db, "Alice".into(), "alice".into(), "s3cr3t".into())
            .await
            .unwrap();
        match login(db, "alice".into(), "s3cr3t".into()).await.unwrap() {
            UserEvent::Logged { token, .. } => {
                let s = validate_token(db, token.clone()).await.unwrap();
                (s.session_id, token)
            }
            _ => panic!("expected Logged event"),
        }
    }

    // ── register ─────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn register_returns_registered_event() {
        let db = db().await;
        let event = register(&db, "Alice".into(), "alice".into(), "s3cr3t".into())
            .await
            .unwrap();
        assert!(matches!(event, UserEvent::Registered { .. }));
        if let UserEvent::Registered {
            display_name,
            user_name,
        } = event
        {
            assert_eq!(display_name, "Alice");
            assert_eq!(user_name, "alice");
        }
    }

    #[tokio::test]
    async fn register_uses_login_as_display_name_when_empty() {
        let db = db().await;
        let event = register(&db, "".into(), "bob".into(), "pw".into())
            .await
            .unwrap();
        if let UserEvent::Registered { display_name, .. } = event {
            assert_eq!(display_name, "bob");
        }
    }

    #[tokio::test]
    async fn register_duplicate_login_returns_error() {
        let db = db().await;
        register(&db, "Alice".into(), "alice".into(), "pw".into())
            .await
            .unwrap();
        let err = register(&db, "Alice2".into(), "alice".into(), "pw".into())
            .await
            .unwrap_err();
        assert!(
            matches!(err, ActorError::Internal(_)),
            "expected Internal on duplicate, got: {err}"
        );
    }

    // ── login ─────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn login_returns_logged_event_with_token() {
        let db = db().await;
        register(&db, "Alice".into(), "alice".into(), "s3cr3t".into())
            .await
            .unwrap();

        let event = login(&db, "alice".into(), "s3cr3t".into())
            .await
            .unwrap();
        assert!(matches!(event, UserEvent::Logged { .. }));
        if let UserEvent::Logged { login, token } = event {
            assert_eq!(login, "alice");
            assert!(!token.is_empty());
        }
    }

    #[tokio::test]
    async fn login_returns_invalid_credentials_on_wrong_password() {
        let db = db().await;
        register(&db, "Alice".into(), "alice".into(), "s3cr3t".into())
            .await
            .unwrap();

        let err = login(&db, "alice".into(), "wrong".into())
            .await
            .unwrap_err();
        assert!(matches!(err, ActorError::InvalidCredentials));
    }

    #[tokio::test]
    async fn login_returns_not_found_for_unknown_login() {
        let db = db().await;
        let err = login(&db, "ghost".into(), "pw".into())
            .await
            .unwrap_err();
        assert!(matches!(err, ActorError::NotFound(_)));
    }

    // ── validate_token ────────────────────────────────────────────────────────

    #[tokio::test]
    async fn validate_token_returns_valid_session_for_fresh_token() {
        let db = db().await;
        let (_, token) = registered_session(&db).await;

        let session = validate_token(&db, token.clone()).await.unwrap();
        assert_eq!(session.login, "alice");
        assert_eq!(session.token, token);
    }

    #[tokio::test]
    async fn validate_token_returns_not_authorized_for_unknown_token() {
        let db = db().await;
        let err = validate_token(&db, "bad-token".into())
            .await
            .unwrap_err();
        assert!(matches!(err, ActorError::NotAuthorized(_)));
    }

    // ── logout ────────────────────────────────────────────────────────────────

    #[tokio::test]
    async fn logout_invalidates_the_session() {
        let db = db().await;
        let (session_id, token) = registered_session(&db).await;

        logout(&db, session_id, "alice").await.unwrap();

        let err = validate_token(&db, token).await.unwrap_err();
        assert!(matches!(err, ActorError::NotAuthorized(_)));
    }

    #[tokio::test]
    async fn logout_unknown_session_returns_not_found() {
        let db = db().await;
        // login still needs a valid user for update_last_seen_all (no-op if no rooms)
        register(&db, "Alice".into(), "alice".into(), "pw".into()).await.unwrap();
        let err = logout(&db, 9999, "alice").await.unwrap_err();
        assert!(matches!(err, ActorError::NotFound(_)));
    }

    #[tokio::test]
    async fn logout_stamps_last_seen_so_reconnect_skips_already_read_messages() {
        use db::member::RoomMemberRepository;
        use db::room::RoomRepository;
        use db::message::MessageRepository;

        let db = db().await;
        let (session_id, _) = registered_session(&db).await;

        // Alice joins a room and the room receives a message while she is online.
        let room = db.create_room("general").await.unwrap();
        db.add_member(room.id, "alice").await.unwrap();
        db.create_message(room.id, "alice", "seen while online").await.unwrap();

        // Alice logs out — last_seen_at must be stamped NOW.
        logout(&db, session_id, "alice").await.unwrap();

        // A new message arrives while Alice is offline (bob must exist due to FK).
        register(&db, "Bob".into(), "bob".into(), "pw".into()).await.unwrap();
        db.create_message(room.id, "bob", "missed while offline").await.unwrap();

        // On reconnect, find_since(last_seen_at) should return only the
        // message posted after logout, not the one seen while online.
        let last_seen = db.get_last_seen(room.id, "alice").await.unwrap();
        let missed = db.find_since(room.id, &last_seen, 100).await.unwrap();

        assert_eq!(missed.len(), 1);
        assert_eq!(missed[0].content, "missed while offline");
    }
}
