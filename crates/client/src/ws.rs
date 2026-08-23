use anyhow::{Context, Result};
use futures_util::{SinkExt, StreamExt};
use model::chat::{ChatEvent, ClientEvent};
use tokio::io::{self, AsyncBufReadExt, BufReader};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{connect_async, tungstenite::client::IntoClientRequest};

use crate::handler;
use crate::room_map;

/// Connect to the WS endpoint, join all `initial_rooms`, then run the
/// interactive read/write loop until the user quits or the server disconnects.
pub async fn run(ws_url: &str, token: &str, initial_rooms: &[String]) -> Result<()> {
    // ── Connect ───────────────────────────────────────────────────────────
    let mut req = ws_url.into_client_request().context("build WS request")?;
    req.headers_mut().insert(
        "Authorization",
        format!("Bearer {token}").parse().context("build auth header")?,
    );
    let (ws_stream, _) = connect_async(req).await.context("WS connect")?;
    let (mut ws_tx, mut ws_rx) = ws_stream.split();

    // ── Send initial joins ────────────────────────────────────────────────
    for room_name in initial_rooms {
        let payload = serde_json::to_string(&ClientEvent::Join {
            room_name: room_name.clone(),
        })
        .context("serialize Join")?;
        ws_tx
            .send(Message::Text(payload.into()))
            .await
            .context("send Join")?;
    }

    println!("Type /help for available commands.\n");

    // ── Shared state ──────────────────────────────────────────────────────
    let rooms = room_map::new();

    // ── Channels ──────────────────────────────────────────────────────────
    let (outbox_tx, mut outbox_rx) = mpsc::channel::<Message>(32);
    let (quit_tx, mut quit_rx)     = mpsc::channel::<()>(1);

    // ── Read task: server → stdout ────────────────────────────────────────
    let rooms_read   = rooms.clone();
    let quit_tx_read = quit_tx.clone();
    let read_task = tokio::spawn(async move {
        while let Some(msg) = ws_rx.next().await {
            match msg {
                Ok(Message::Text(raw)) => match serde_json::from_str::<ChatEvent>(&raw) {
                    Ok(event) => {
                        if handler::process_server_event(event, &rooms_read) { break; }
                    }
                    Err(e) => eprintln!("deserialize error: {e}"),
                },
                Ok(Message::Close(_)) => { eprintln!("Server closed connection."); break; }
                Err(e)                => { eprintln!("WS receive error: {e}"); break; }
                _                     => {}
            }
        }
        let _ = quit_tx_read.send(()).await;
    });

    // ── Write task: stdin → outbox ────────────────────────────────────────
    let rooms_write    = rooms.clone();
    let outbox_tx_write = outbox_tx.clone();
    let quit_tx_write   = quit_tx.clone();
    let write_task = tokio::spawn(async move {
        let stdin = BufReader::new(io::stdin());
        let mut lines = stdin.lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let line = line.trim().to_owned();
            if line.is_empty() { continue; }
            if handler::process_user_input(&line, &rooms_write, &outbox_tx_write).await {
                break;
            }
        }
        let _ = quit_tx_write.send(()).await;
    });

    // ── Pump task: outbox → ws_tx ─────────────────────────────────────────
    let pump_task = tokio::spawn(async move {
        while let Some(msg) = outbox_rx.recv().await {
            if ws_tx.send(msg).await.is_err() { break; }
        }
    });

    // ── Wait for shutdown ─────────────────────────────────────────────────
    quit_rx.recv().await;

    // Gracefully leave all remaining rooms.
    for room_id in room_map::all_ids(&rooms) {
        if let Ok(payload) = serde_json::to_string(&ClientEvent::Leave { room_id }) {
            let _ = outbox_tx.send(Message::Text(payload.into())).await;
        }
    }
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;

    read_task.abort();
    write_task.abort();
    pump_task.abort();

    Ok(())
}
