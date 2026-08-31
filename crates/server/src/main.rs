mod config;
mod error;
mod handlers;
mod password;
mod routes;
#[cfg(test)]
mod tests;

use db::session::SessionRepository;
use db::sqlite::Sqlite;

use crate::error::handle_rejection;
use crate::routes::chat_actor::ChatHandle;
use crate::routes::user::UserHandle;
use dotenv::dotenv;
use std::env;
use tokio::signal;
use tokio::sync::oneshot;
use tracing_subscriber::EnvFilter;
use warp::Filter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenv().ok();
    //Init logs - default trace
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("debug")),
        )
        .with_writer(std::io::stdout)
        .init();

    let (ctrl_c_tx, ctrl_c_rx) = oneshot::channel::<()>();
    let ctrl_c_signal = async move {
        let _ = ctrl_c_rx.await;

        tracing::info!("Doing gracefully shutdown ! ")
    };

    let crtl_c_task = tokio::spawn(async move {
        if let Err(e) = signal::ctrl_c().await {
            tracing::warn!("Failed to receive ctrl-c terminaison: {}", e);
            return;
        }
        let _ = ctrl_c_tx.send(());
    });

    let server_config = config::ServerConfig::new(
        env::var("HOST")?.as_str(),
        env::var("PORT")?.parse::<u16>()?,
    );

    let db_path = env::var("DATABASE_URL")?;
    let db = Sqlite::new(&db_path).await?;
    let cleanup_db = db.clone();

    let user_handle = UserHandle::new(db.clone());
    let chat_handle = ChatHandle::new(db);

    let server =
        warp::serve(routes::all_routes(user_handle, chat_handle).recover(handle_rejection))
            .bind(server_config.addr())
            .await
            .graceful(ctrl_c_signal);

    println!(
        "Server running on : http://{}::{}",
        server_config.addr().ip(),
        server_config.addr().port()
    );

    server.run().await;

    crtl_c_task.await?;

    if let Err(e) = cleanup_db.clear_sessions().await {
        tracing::warn!("Failed to clear sessions on shutdown: {e}");
    }

    tracing::info!("Server shutdown");
    Ok(())
}
