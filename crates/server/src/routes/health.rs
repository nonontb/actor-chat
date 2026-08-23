use warp::{Filter, Rejection, Reply, http::StatusCode, reply::Response};

pub fn health_route() -> impl Filter<Extract = impl Reply, Error = Rejection> + Clone {
    warp::path!("health").and_then(ok)
}

async fn ok() -> Result<Response, Rejection> {
    Ok(warp::reply::with_status("OK", StatusCode::OK).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn health_returns_200_ok() {
        let filter = health_route();

        let response = warp::test::request()
            .method("GET")
            .path("/health")
            .reply(&filter)
            .await;

        assert_eq!(response.status(), 200);
        assert_eq!(response.body(), "OK");
    }

    #[tokio::test]
    async fn health_returns_404_on_wrong_path() {
        let filter = health_route();

        let response = warp::test::request()
            .method("GET")
            .path("/healthz")
            .reply(&filter)
            .await;

        assert_eq!(response.status(), 404);
    }
}
