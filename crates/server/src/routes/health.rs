use warp::{Filter, Rejection, Reply, http::StatusCode, reply::Response};

pub fn health_route() -> impl Filter<Extract = impl Reply, Error = Rejection> + Clone {
    warp::path!("health").and_then(ok)
}

async fn ok() -> Result<Response, Rejection> {
    Ok(warp::reply::with_status("OK", StatusCode::OK).into_response())
}
