use anyhow::{Context, Result, bail};
use futures_util::{SinkExt, StreamExt};
use model::chat::{ChatEvent, ClientEvent};
use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};
use tokio::io::{self, AsyncBufReadExt, BufReader};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{connect_async, tungstenite::client::IntoClientRequest};

// ── Display helpers ───────────────────────────────────────────────────────────

fn print_message(from: &str, content: &str, at: &str) {
    println!("[{at}] {from}: {content}");
}

fn print_history_message(from: &str, content: &str, at: &str) {
    println!("[history][{at}] {from}: {content}");
}

fn print_server_error(reason: &str) {
    eprintln!("⚠ server: {reason}");
}

// ── Read-task logic ───────────────────────────────────────────────────────────

/// Handles an incoming `ChatEvent` from the server.
/// Returns `true` if the read loop should terminate.
fn process_server_event(event: ChatEvent) -> bool {
    match event {
        ChatEvent::Message {
            from,
            content,
            at,
            ..
        } => {
            print_message(&from, &content, &at);
            false
        }
        ChatEvent::Left { .. } => {
            println!("✓ Left room.");
            true
        }
        ChatEvent::Error { reason } => {
            print_server_error(&reason);
            false
        }
        ChatEvent::History { messages, .. } => {
            for m in messages {
                if let ChatEvent::Message {
                    from, content, at, ..
                } = m
                {
                    print_history_message(&from, &content, &at);
                }
            }
            false
        }
        // Joined is only expected during the handshake phase, ignore here.
        _ => false,
    }
}

// ── Write-task logic ──────────────────────────────────────────────────────────

/// Parses a user input line and pushes the matching `ClientEvent` frame into
/// `outbox_tx`. Returns `true` if the write loop should terminate.
async fn process_user_input(
    line: &str,
    room_id: i64,
    outbox_tx: &mpsc::Sender<Message>,
) -> bool {
    if line == "/quit" {
        return true;
    }

    let event = ClientEvent::Message {
        room_id,
        content: line.to_owned(),
    };

    let payload = match serde_json::to_string(&event) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("serialize error: {e}");
            return false;
        }
    };

    outbox_tx.send(Message::Text(payload.into())).await.is_err()
}

// ── Public entry-point ────────────────────────────────────────────────────────

/// Connects to the WS endpoint, joins `room_name`, then runs the
/// read + write tasks until the user quits or the server disconnects.
pub async fn run(ws_url: &str, token: &str, room_name: &str) -> Result<()> {
    // ── Connect ───────────────────────────────────────────────────────────
    let mut req = ws_url.into_client_request().context("build WS request")?;
    req.headers_mut().insert(
        "Authorization",
        format!("Bearer {token}")
            .parse()
            .context("build auth header")?,
    );

    let (ws_stream, _) = connect_async(req).await.context("WS connect")?;
    let (mut ws_tx, mut ws_rx) = ws_stream.split();

    // ── Join room ─────────────────────────────────────────────────────────
    let join_msg = serde_json::to_string(&ClientEvent::Join {
        room_name: room_name.to_owned(),
    })
    .context("serialize Join")?;
    ws_tx
        .send(Message::Text(join_msg.into()))
        .await
        .context("send Join")?;

    // Wait for the Joined ack to get the room_id.
    let room_id = Arc::new(AtomicI64::new(-1));
    {
        let room_id = Arc::clone(&room_id);
        while let Some(msg) = ws_rx.next().await {
            match msg.context("WS recv during join")? {
                Message::Text(raw) => {
                    match serde_json::from_str::<ChatEvent>(&raw) {
                        Ok(ChatEvent::Joined {
                            room_id: rid,
                            room_name: rname,
                        }) => {
                            println!("✓ Joined room «{rname}» (id={rid})");
                            room_id.store(rid, Ordering::SeqCst);
                            break;
                        }
                        Ok(ChatEvent::Message { from, content, .. }) => {
                            // History replayed before Joined ack.
                            println!("[history] {from}: {content}");
                        }
                        Ok(ChatEvent::Error { reason }) => {
                            bail!("server error on join: {reason}");
                        }
                        _ => {}
                    }
                }
                Message::Close(_) => {
                    bail!("server closed connection before Join ack");
                }
                _ => {}
            }
        }
    }

    let rid = room_id.load(Ordering::SeqCst);
    if rid == -1 {
        bail!("never received Joined ack");
    }

    println!("Type a message and press Enter. Ctrl+C or /quit to exit.\n");

    // ── Channels ──────────────────────────────────────────────────────────
    let (outbox_tx, mut outbox_rx) = mpsc::channel::<Message>(32);
    let (quit_tx, mut quit_rx) = mpsc::channel::<()>(1);

    let quit_tx_for_read = quit_tx.clone();
    let quit_tx_for_write = quit_tx.clone();

    // ── Read task: server → stdout ────────────────────────────────────────
    let read_task = tokio::spawn(async move {
        while let Some(msg) = ws_rx.next().await {
            match msg {
                Ok(Message::Text(raw)) => {
                    match serde_json::from_str::<ChatEvent>(&raw) {
                        Ok(event) => {
                            if process_server_event(event) {
                                break;
                            }
                        }
                        Err(e) => eprintln!("deserialize error: {e}"),
                    }
                }
                Ok(Message::Close(_)) => {
                    eprintln!("Server closed connection.");
                    break;
                }
                Err(e) => {
                    eprintln!("WS receive error: {e}");
                    break;
                }
                _ => {}
            }
        }
        let _ = quit_tx_for_read.send(()).await;
    });

    // ── Write task: stdin → outbox ────────────────────────────────────────
    let outbox_tx_write = outbox_tx.clone();
    let write_task = tokio::spawn(async move {
        let stdin = BufReader::new(io::stdin());
        let mut lines = stdin.lines();

        while let Ok(Some(line)) = lines.next_line().await {
            let line = line.trim().to_owned();
            if line.is_empty() {
                continue;
            }
            if process_user_input(&line, rid, &outbox_tx_write).await {
                break;
            }
        }
        let _ = quit_tx_for_write.send(()).await;
    });

    // ── Pump task: drains outbox → ws_tx ─────────────────────────────────
    let pump_task = tokio::spawn(async move {
        while let Some(msg) = outbox_rx.recv().await {
            if ws_tx.send(msg).await.is_err() {
                break;
            }
        }
    });

    // ── Wait for shutdown signal ──────────────────────────────────────────
    quit_rx.recv().await;

    // Send Leave before closing.
    let leave = ClientEvent::Leave { room_id: rid };
    if let Ok(payload) = serde_json::to_string(&leave) {
        let _ = outbox_tx.send(Message::Text(payload.into())).await;
        // Give the pump a moment to flush.
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }

    read_task.abort();
    write_task.abort();
    pump_task.abort();

    Ok(())
}
