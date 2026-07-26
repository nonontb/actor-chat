use bcrypt::BcryptError;
use db::error::DBError;
use std::convert::Infallible;
use std::env::VarError;
use thiserror::Error;
use tracing;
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
