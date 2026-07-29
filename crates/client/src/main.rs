mod http;
mod ws;

use anyhow::{Context, Result};
use clap::Parser;
use reqwest::Client;

#[derive(Parser, Debug)]
#[command(name = "chatter", about = "CLI chat client")]
struct Args {
    /// Server host
    #[arg(long, default_value = "127.0.0.1")]
    host: String,

    /// Server port
    #[arg(long, default_value_t = 8888)]
    port: u16,

    /// Login (username)
    #[arg(long)]
    login: String,

    /// Password
    #[arg(long)]
    password: String,

    /// Room name to join
    #[arg(long)]
    room: String,

    /// Register a new account before logging in
    #[arg(long, default_value_t = false)]
    register: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    let base_url = format!("http://{}:{}", args.host, args.port);
    let ws_url = format!("ws://{}:{}/ws", args.host, args.port);

    let client = Client::new();

    // ── Register if requested ────────────────────────────────────────────
    if args.register {
        http::register(&client, &base_url, &args.login, &args.password)
            .await
            .context("registration failed")?;
        println!("✓ Account created for «{}»", args.login);
    }

    // ── Login ────────────────────────────────────────────────────────────
    let session = http::login(&client, &base_url, &args.login, &args.password)
        .await
        .context("login failed")?;
    println!("✓ Logged in as «{}»", session.login);

    // ── Run WS session ───────────────────────────────────────────────────
    let run_result = tokio::select! {
        res = ws::run(&ws_url, &session.token, &args.room) => res,
        _ = tokio::signal::ctrl_c() => {
            println!("\nCtrl+C — disconnecting…");
            Ok(())
        }
    };

    // ── Logout ───────────────────────────────────────────────────────────
    if let Err(e) = http::logout(&client, &base_url, &session.token).await {
        eprintln!("⚠ logout error (ignored): {e}");
    } else {
        println!("✓ Logged out.");
    }

    run_result
}
