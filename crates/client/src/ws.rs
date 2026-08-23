use anyhow::{Context, Result};
use futures_util::{SinkExt, StreamExt};
use model::chat::{ChatEvent, ClientEvent};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use tokio::io::{self, AsyncBufReadExt, BufReader};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{connect_async, tungstenite::client::IntoClientRequest};

// room_id → room_name — shared between read and write tasks.
type RoomMap = Arc<RwLock<HashMap<i64, String>>>;

// ── Display helpers ───────────────────────────────────────────────────────────

fn room_label(rooms: &HashMap<i64, String>, room_id: i64) -> String {
    rooms
        .get(&room_id)
        .map(|n| format!("[#{n}]"))
        .unwrap_or_else(|| format!("[room:{room_id}]"))
}

fn print_live(rooms: &HashMap<i64, String>, room_id: i64, from: &str, content: &str, at: &str) {
    println!("{} [{at}] {from}: {content}", room_label(rooms, room_id));
}

fn print_history(rooms: &HashMap<i64, String>, room_id: i64, from: &str, content: &str, at: &str) {
    println!("{} [history][{at}] {from}: {content}", room_label(rooms, room_id));
}

fn print_help() {
    println!("Commands:");
    println!("  /rooms                — list joined rooms");
    println!("  /join <room>          — join a room");
    println!("  /leave <room>         — leave a room");
    println!("  /msg <room> <text>    — send to a specific room");
    println!("  /quit                 — disconnect and exit");
    println!("  <text>                — send to the only joined room (if exactly one)");
}

// ── Server event handler ──────────────────────────────────────────────────────

/// Process one incoming `ChatEvent`. Returns `true` when the session should end.
fn process_server_event(event: ChatEvent, rooms: &RoomMap) -> bool {
    match event {
        ChatEvent::Joined { room_id, room_name } => {
            rooms
                .write()
                .unwrap()
                .insert(room_id, room_name.clone());
            println!("✓ Joined room «{room_name}» (id={room_id})");
            false
        }
        ChatEvent::Left { room_id } => {
            let name = rooms
                .write()
                .unwrap()
                .remove(&room_id)
                .unwrap_or_else(|| room_id.to_string());
            println!("✓ Left room «{name}»");
            // Terminate when the last room has been left.
            rooms.read().unwrap().is_empty()
        }
        ChatEvent::Message {
            room_id,
            from,
            content,
            at,
            ..
        } => {
            print_live(&rooms.read().unwrap(), room_id, &from, &content, &at);
            false
        }
        ChatEvent::History { room_id, messages } => {
            let guard = rooms.read().unwrap();
            for m in messages {
                if let ChatEvent::Message {
                    from, content, at, ..
                } = m
                {
                    print_history(&guard, room_id, &from, &content, &at);
                }
            }
            false
        }
        ChatEvent::Error { reason } => {
            eprintln!("⚠ server: {reason}");
            false
        }
    }
}

// ── User input handler ────────────────────────────────────────────────────────

/// Parse one line from stdin and push the matching WS frame into `outbox_tx`.
/// Returns `true` when the session should end.
async fn process_user_input(
    line: &str,
    rooms: &RoomMap,
    outbox_tx: &mpsc::Sender<Message>,
) -> bool {
    // /quit
    if line == "/quit" {
        return true;
    }

    // /help
    if line == "/help" {
        print_help();
        return false;
    }

    // /rooms — list currently joined rooms
    if line == "/rooms" {
        let guard = rooms.read().unwrap();
        if guard.is_empty() {
            println!("(no rooms joined — use /join <room>)");
        } else {
            println!("Joined rooms ({}):", guard.len());
            let mut entries: Vec<_> = guard.iter().collect();
            entries.sort_by_key(|(_, n)| n.as_str());
            for (id, name) in entries {
                println!("  #{name}  (id={id})");
            }
        }
        return false;
    }

    // /join <room_name>
    if let Some(room_name) = line.strip_prefix("/join ") {
        let room_name = room_name.trim().to_owned();
        if room_name.is_empty() {
            eprintln!("usage: /join <room_name>");
            return false;
        }
        return send_event(outbox_tx, ClientEvent::Join { room_name }).await;
    }

    // /leave <room_name>
    if let Some(room_name) = line.strip_prefix("/leave ") {
        let room_name = room_name.trim().to_owned();
        if room_name.is_empty() {
            eprintln!("usage: /leave <room_name>");
            return false;
        }
        let room_id = rooms
            .read()
            .unwrap()
            .iter()
            .find(|(_, n)| n.as_str() == room_name)
            .map(|(id, _)| *id);

        match room_id {
            Some(id) => return send_event(outbox_tx, ClientEvent::Leave { room_id: id }).await,
            None => {
                eprintln!("⚠ not a member of room «{room_name}»");
                return false;
            }
        }
    }

    // /msg <room_name> <text>
    if let Some(rest) = line.strip_prefix("/msg ") {
        match rest.split_once(' ') {
            Some((room_name, content)) => {
                let room_id = rooms
                    .read()
                    .unwrap()
                    .iter()
                    .find(|(_, n)| n.as_str() == room_name)
                    .map(|(id, _)| *id);

                match room_id {
                    Some(id) => {
                        return send_event(
                            outbox_tx,
                            ClientEvent::Message {
                                room_id: id,
                                content: content.to_owned(),
                            },
                        )
                        .await
                    }
                    None => {
                        eprintln!("⚠ not a member of room «{room_name}»");
                        return false;
                    }
                }
            }
            None => {
                eprintln!("usage: /msg <room_name> <message>");
                return false;
            }
        }
    }

    // Unknown command
    if line.starts_with('/') {
        eprintln!("⚠ unknown command — type /help for available commands");
        return false;
    }

    // Plain text — auto-route when exactly one room is joined.
    // Extract what we need then drop the guard before any await.
    let route = {
        let guard = rooms.read().unwrap();
        match guard.len() {
            0 => None,
            1 => {
                let (&id, _) = guard.iter().next().unwrap();
                Some(Ok(id))
            }
            n => Some(Err(n)),
        }
    };

    match route {
        None => {
            eprintln!("⚠ not in any room — use /join <room_name> first");
            false
        }
        Some(Ok(room_id)) => {
            send_event(
                outbox_tx,
                ClientEvent::Message {
                    room_id,
                    content: line.to_owned(),
                },
            )
            .await
        }
        Some(Err(n)) => {
            eprintln!("⚠ joined {n} rooms — use /msg <room_name> <text> to specify the target");
            false
        }
    }
}

/// Serialize a `ClientEvent` and push it into the outbox channel.
/// Returns `true` if the channel is closed (session should end).
async fn send_event(outbox_tx: &mpsc::Sender<Message>, event: ClientEvent) -> bool {
    match serde_json::to_string(&event) {
        Ok(payload) => outbox_tx
            .send(Message::Text(payload.into()))
            .await
            .is_err(),
        Err(e) => {
            eprintln!("serialize error: {e}");
            false
        }
    }
}

// ── Public entry-point ────────────────────────────────────────────────────────

/// Connect to the WS endpoint, join all `initial_rooms`, then run the
/// interactive read/write loop until the user quits or the server disconnects.
pub async fn run(ws_url: &str, token: &str, initial_rooms: &[String]) -> Result<()> {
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

    // ── Shared room map ───────────────────────────────────────────────────
    let room_map: RoomMap = Arc::new(RwLock::new(HashMap::new()));

    // ── Channels ──────────────────────────────────────────────────────────
    let (outbox_tx, mut outbox_rx) = mpsc::channel::<Message>(32);
    let (quit_tx, mut quit_rx) = mpsc::channel::<()>(1);

    // ── Read task: server → stdout ────────────────────────────────────────
    let rooms_read = Arc::clone(&room_map);
    let quit_tx_read = quit_tx.clone();
    let read_task = tokio::spawn(async move {
        while let Some(msg) = ws_rx.next().await {
            match msg {
                Ok(Message::Text(raw)) => match serde_json::from_str::<ChatEvent>(&raw) {
                    Ok(event) => {
                        if process_server_event(event, &rooms_read) {
                            break;
                        }
                    }
                    Err(e) => eprintln!("deserialize error: {e}"),
                },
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
        let _ = quit_tx_read.send(()).await;
    });

    // ── Write task: stdin → outbox ────────────────────────────────────────
    let rooms_write = Arc::clone(&room_map);
    let outbox_tx_write = outbox_tx.clone();
    let quit_tx_write = quit_tx.clone();
    let write_task = tokio::spawn(async move {
        let stdin = BufReader::new(io::stdin());
        let mut lines = stdin.lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let line = line.trim().to_owned();
            if line.is_empty() {
                continue;
            }
            if process_user_input(&line, &rooms_write, &outbox_tx_write).await {
                break;
            }
        }
        let _ = quit_tx_write.send(()).await;
    });

    // ── Pump task: outbox → ws_tx ─────────────────────────────────────────
    let pump_task = tokio::spawn(async move {
        while let Some(msg) = outbox_rx.recv().await {
            if ws_tx.send(msg).await.is_err() {
                break;
            }
        }
    });

    // ── Wait for shutdown ─────────────────────────────────────────────────
    quit_rx.recv().await;

    // Gracefully leave all remaining rooms.
    let remaining: Vec<i64> = room_map.read().unwrap().keys().copied().collect();
    for room_id in remaining {
        if let Ok(payload) =
            serde_json::to_string(&ClientEvent::Leave { room_id })
        {
            let _ = outbox_tx.send(Message::Text(payload.into())).await;
        }
    }
    // Give the pump a moment to flush the Leave frames.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;

    read_task.abort();
    write_task.abort();
    pump_task.abort();

    Ok(())
}
