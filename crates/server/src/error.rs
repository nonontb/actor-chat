use bcrypt::BcryptError;
use db::error::DBError;
use std::convert::Infallible;
use std::env::VarError;
use thiserror::Error;
use warp::{
    Rejection, http,
    reject::Reject,
    reply::{self, Reply, WithStatus},
};

#[derive(Error, Debug)]
pub enum ActorError {
    #[error("Internal server error: {0}")]
    Internal(DBError),

    #[error("Missing env var: {0}")]
    MissingEnv(#[from] VarError),

    #[error("Internal server error: {0}")]
    HashError(#[from] BcryptError),

    #[error("Resource not found {0}")]
    NotFound(String),

    #[error("Provided credentials invalid")]
    InvalidCredentials,

    #[error("User not authorized {0}")]
    NotAuthorized(String),

    #[error("Actor communication disrupted")]
    ChannelDropped,

    #[error("Actor task terminated unexpectedly")]
    ActorDropped,
}

impl Reject for ActorError {}

impl From<DBError> for ActorError {
    fn from(value: DBError) -> Self {
        match value {
            DBError::NoRecord { field: _, value } => ActorError::NotFound(value),
            DBError::EmptyResult(v) => ActorError::NotFound(v),
            _ => ActorError::Internal(value),
        }
    }
}

pub async fn handle_rejection(reject: Rejection) -> Result<impl Reply, Infallible> {
    tracing::error!("{:?}", reject);
    if reject.is_not_found() {
        return Ok(reply::with_status(
            // reply::json(
            //     &ResponseWrapper::<()>::err(
            "Resource not found".to_string(),
            // )),
            http::StatusCode::NOT_FOUND,
        ));
    }

    if let Some(e) = reject.find::<warp::filters::body::BodyDeserializeError>() {
        return Ok(reply::with_status(
            // reply::json(
            //     &ResponseWrapper::<()>::err(
            format!("Request body malformed: {e}"),
            // )),
            http::StatusCode::BAD_REQUEST,
        ));
    };

    if let Some(error) = reject.find::<ActorError>() {
        tracing::error!("{}", error);
        match *error {
            ActorError::Internal(_) => Ok(build_err_response(
                http::StatusCode::INTERNAL_SERVER_ERROR,
                "An internal Database error occured",
            )),
            ActorError::HashError(_) => Ok(build_err_response(
                http::StatusCode::INTERNAL_SERVER_ERROR,
                "An internal Application error occured",
            )),
            ActorError::NotFound(_) => Ok(build_err_response(
                http::StatusCode::NOT_FOUND,
                "Resource {} not found",
            )),
            ActorError::ChannelDropped => Ok(build_err_response(
                http::StatusCode::INTERNAL_SERVER_ERROR,
                "Internal server error",
            )),
            ActorError::ActorDropped => Ok(build_err_response(
                http::StatusCode::INTERNAL_SERVER_ERROR,
                "Internal server error",
            )),
            ActorError::InvalidCredentials => Ok(build_err_response(
                http::StatusCode::UNAUTHORIZED,
                "Resource not found",
            )),
            ActorError::NotAuthorized(_) => Ok(build_err_response(
                http::StatusCode::UNAUTHORIZED,
                "Session {} is not valid",
            )),
            ActorError::MissingEnv(_) => Ok(build_err_response(
                http::StatusCode::PRECONDITION_REQUIRED,
                "Missing environment variable",
            )),
        }
    } else {
        Ok(build_err_response(
            http::StatusCode::INTERNAL_SERVER_ERROR,
            "Unexpected error",
        ))
    }
}

fn build_err_response(code: http::StatusCode, msg: &str) -> WithStatus<String> {
    reply::with_status(
        // reply::json(&ResponseWrapper::<()>::err(
        msg.to_string(), // ))
        code,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use db::error::DBError;

    // ── From<DBError> conversions ─────────────────────────────────────────────

    #[test]
    fn db_no_record_maps_to_actor_not_found() {
        let db_err = DBError::NoRecord {
            field: "login".into(),
            value: "ghost".into(),
        };
        let actor_err = ActorError::from(db_err);
        assert!(
            matches!(actor_err, ActorError::NotFound(_)),
            "expected NotFound, got: {actor_err}"
        );
    }

    #[test]
    fn db_empty_result_maps_to_actor_not_found() {
        let db_err = DBError::EmptyResult("User".into());
        let actor_err = ActorError::from(db_err);
        assert!(
            matches!(actor_err, ActorError::NotFound(_)),
            "expected NotFound, got: {actor_err}"
        );
    }

    #[test]
    fn db_already_exists_maps_to_actor_internal() {
        let db_err = DBError::AlreadyExists("room".into());
        let actor_err = ActorError::from(db_err);
        assert!(
            matches!(actor_err, ActorError::Internal(_)),
            "expected Internal, got: {actor_err}"
        );
    }

    // ── Display messages ──────────────────────────────────────────────────────

    #[test]
    fn not_found_display_contains_the_value() {
        let err = ActorError::NotFound("my-resource".into());
        assert!(err.to_string().contains("my-resource"));
    }

    #[test]
    fn not_authorized_display_contains_the_value() {
        let err = ActorError::NotAuthorized("bad-token".into());
        assert!(err.to_string().contains("bad-token"));
    }

    #[test]
    fn invalid_credentials_display_is_non_empty() {
        let err = ActorError::InvalidCredentials;
        assert!(!err.to_string().is_empty());
    }

    #[test]
    fn channel_dropped_display_is_non_empty() {
        let err = ActorError::ChannelDropped;
        assert!(!err.to_string().is_empty());
    }

    #[test]
    fn actor_dropped_display_is_non_empty() {
        let err = ActorError::ActorDropped;
        assert!(!err.to_string().is_empty());
    }

    // ── handle_rejection ─────────────────────────────────────────────────────

    #[tokio::test]
    async fn handle_rejection_returns_404_for_warp_not_found() {
        let rejection = warp::reject::not_found();
        let response = handle_rejection(rejection).await.unwrap();
        let response = response.into_response();
        assert_eq!(response.status(), http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn handle_rejection_returns_401_for_invalid_credentials() {
        let rejection = warp::reject::custom(ActorError::InvalidCredentials);
        let response = handle_rejection(rejection).await.unwrap();
        let response = response.into_response();
        assert_eq!(response.status(), http::StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn handle_rejection_returns_500_for_channel_dropped() {
        let rejection = warp::reject::custom(ActorError::ChannelDropped);
        let response = handle_rejection(rejection).await.unwrap();
        let response = response.into_response();
        assert_eq!(response.status(), http::StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[tokio::test]
    async fn handle_rejection_returns_500_for_actor_dropped() {
        let rejection = warp::reject::custom(ActorError::ActorDropped);
        let response = handle_rejection(rejection).await.unwrap();
        let response = response.into_response();
        assert_eq!(response.status(), http::StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[tokio::test]
    async fn handle_rejection_returns_404_for_not_found_error() {
        let rejection = warp::reject::custom(ActorError::NotFound("x".into()));
        let response = handle_rejection(rejection).await.unwrap();
        let response = response.into_response();
        assert_eq!(response.status(), http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn handle_rejection_returns_401_for_not_authorized() {
        let rejection = warp::reject::custom(ActorError::NotAuthorized("tok".into()));
        let response = handle_rejection(rejection).await.unwrap();
        let response = response.into_response();
        assert_eq!(response.status(), http::StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn handle_rejection_returns_428_for_missing_env() {
        let rejection = warp::reject::custom(ActorError::MissingEnv(
            std::env::VarError::NotPresent,
        ));
        let response = handle_rejection(rejection).await.unwrap();
        let response = response.into_response();
        assert_eq!(response.status(), http::StatusCode::PRECONDITION_REQUIRED);
    }

    #[tokio::test]
    async fn handle_rejection_returns_500_for_unknown_rejection() {
        // A custom rejection type that is NOT an ActorError
        #[derive(Debug)]
        struct UnknownError;
        impl warp::reject::Reject for UnknownError {}

        let rejection = warp::reject::custom(UnknownError);
        let response = handle_rejection(rejection).await.unwrap();
        let response = response.into_response();
        assert_eq!(response.status(), http::StatusCode::INTERNAL_SERVER_ERROR);
    }
}
