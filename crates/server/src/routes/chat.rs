use super::chat_actor::{ChatHandle, ChatMessage, JoinResult, ReconnectEntry};
use super::user::UserHandle;
use crate::routes::auth::with_auth;

use futures_util::{SinkExt, StreamExt};
use model::chat::{ChatEvent, ClientEvent};
use model::user::ValidSession;
use tokio::sync::{broadcast, oneshot};
use warp::ws::{Message, WebSocket};
use warp::{Filter, Rejection, Reply};

// ---------------------------------------------------------------------------
// Route
// ---------------------------------------------------------------------------

pub fn chat_route(
    user_handle: UserHandle,
    chat_handle: ChatHandle,
) -> impl Filter<Extract = impl Reply, Error = Rejection> + Clone {
    warp::path!("ws")
        .and(warp::ws())
        .and(with_auth(user_handle.sender))
        .and(warp::any().map(move || chat_handle.clone()))
        .and_then(ws_upgrade_handler)
}

async fn ws_upgrade_handler(
    ws: warp::ws::Ws,
    session: ValidSession,
    chat_handle: ChatHandle,
) -> Result<impl Reply, Rejection> {
    Ok(ws.on_upgrade(move |websocket| handle_ws(websocket, session, chat_handle)))
}

// ---------------------------------------------------------------------------
// Connection handler
// ---------------------------------------------------------------------------

async fn handle_ws(ws: WebSocket, session: ValidSession, chat_handle: ChatHandle) {
    let (mut ws_tx, mut ws_rx) = ws.split();

    // Re-attach all rooms the user was a member of before disconnecting.
    let mut subscriptions: Vec<(i64, broadcast::Receiver<ChatEvent>)> =
        match reconnect(&chat_handle, &session).await {
            Ok(entries) => {
                for entry in &entries {
                    // Replay missed messages.
                    for event in &entry.missed {
                        send_event(&mut ws_tx, event).await;
                    }
                    // Ack the re-joined room.
                    send_event(
                        &mut ws_tx,
                        &ChatEvent::Joined {
                            room_id: entry.room_id,
                            room_name: entry.room_name.clone(),
                        },
                    )
                    .await;
                }
                entries
                    .into_iter()
                    .map(|e| (e.room_id, e.receiver))
                    .collect()
            }
            Err(e) => {
                tracing::warn!("reconnect failed for {}: {e}", session.login);
                Vec::new()
            }
        };

    loop {
        tokio::select! {
            // ── Incoming WS message ──────────────────────────────────────
            result = ws_rx.next() => {
                match result {
                    Some(Ok(msg)) if msg.is_text() || msg.is_binary() => {
                        let raw = match msg.to_str() {
                            Ok(s) => s,
                            Err(_) => {
                                send_error(&mut ws_tx, "message is not valid UTF-8".into()).await;
                                continue;
                            }
                        };
                        tracing::debug!("WS recv [{}]: {}", session.login, raw);

                        let event: ClientEvent = match serde_json::from_str(raw) {
                            Ok(e) => e,
                            Err(err) => {
                                send_error(&mut ws_tx, format!("bad request: {err}")).await;
                                continue;
                            }
                        };

                        match event {
                            ClientEvent::Join { room_name } => {
                                match join(&chat_handle, &session, room_name).await {
                                    Ok(result) => {
                                        // Replay missed messages first.
                                        for m in &result.missed {
                                            send_event(&mut ws_tx, m).await;
                                        }
                                        send_event(
                                            &mut ws_tx,
                                            &ChatEvent::Joined {
                                                room_id: result.room_id,
                                                room_name: result.room_name.clone(),
                                            },
                                        )
                                        .await;
                                        subscriptions.push((result.room_id, result.receiver));
                                    }
                                    Err(e) => send_error(&mut ws_tx, e.to_string()).await,
                                }
                            }

                            ClientEvent::Leave { room_id } => {
                                subscriptions.retain(|(id, _)| *id != room_id);
                                match leave(&chat_handle, &session, room_id).await {
                                    Ok(()) => {
                                        send_event(
                                            &mut ws_tx,
                                            &ChatEvent::Left { room_id },
                                        )
                                        .await;
                                    }
                                    Err(e) => send_error(&mut ws_tx, e.to_string()).await,
                                }
                            }

                            ClientEvent::Message { room_id, content } => {
                                if let Err(e) =
                                    send_message(&chat_handle, &session, room_id, content).await
                                {
                                    send_error(&mut ws_tx, e.to_string()).await;
                                }
                            }

                            ClientEvent::History { room_id, before_id, limit } => {
                                match history(&chat_handle, room_id, before_id, limit).await {
                                    Ok(event) => send_event(&mut ws_tx, &event).await,
                                    Err(e) => send_error(&mut ws_tx, e.to_string()).await,
                                }
                            }
                        }
                    }
                    Some(Ok(msg)) if msg.is_close() => {
                        tracing::info!("WS close [{}]", session.login);
                        break;
                    }
                    Some(Err(e)) => {
                        tracing::warn!("WS error [{}]: {e}", session.login);
                        break;
                    }
                    None => break,
                    _ => {}
                }
            }

            // ── Broadcast fan-in — push room messages to this client ─────
            Some((room_id, event)) = next_broadcast(&mut subscriptions) => {
                // Filter out messages sent by this user (they already see their own).
                let from = match &event {
                    ChatEvent::Message { from, .. } => from.as_str(),
                    _ => "",
                };
                if from != session.login.as_str() {
                    send_event(&mut ws_tx, &event).await;
                }
                // If the receiver was lagged and is now closed, clean it up.
                let _ = room_id; // used implicitly via subscriptions
            }
        }
    }

    // ── Disconnect: stamp last_seen for all active rooms ─────────────────
    let _ = chat_handle
        .sender
        .send(ChatMessage::Disconnect {
            login: session.login.clone(),
        })
        .await;

    tracing::info!("WS disconnected [{}]", session.login);
}

// ---------------------------------------------------------------------------
// Actor helpers (thin wrappers to keep handle_ws readable)
// ---------------------------------------------------------------------------

async fn reconnect(
    chat_handle: &ChatHandle,
    session: &ValidSession,
) -> Result<Vec<ReconnectEntry>, crate::error::ActorError> {
    let (tx, rx) = oneshot::channel();
    chat_handle
        .sender
        .send(ChatMessage::Reconnect {
            login: session.login.clone(),
            reply_to: tx,
        })
        .await
        .map_err(|_| crate::error::ActorError::ActorDropped)?;
    rx.await
        .map_err(|_| crate::error::ActorError::ChannelDropped)?
}

async fn join(
    chat_handle: &ChatHandle,
    session: &ValidSession,
    room_name: String,
) -> Result<JoinResult, crate::error::ActorError> {
    let (tx, rx) = oneshot::channel();
    chat_handle
        .sender
        .send(ChatMessage::Join {
            room_name,
            login: session.login.clone(),
            reply_to: tx,
        })
        .await
        .map_err(|_| crate::error::ActorError::ActorDropped)?;
    rx.await
        .map_err(|_| crate::error::ActorError::ChannelDropped)?
}

async fn leave(
    chat_handle: &ChatHandle,
    session: &ValidSession,
    room_id: i64,
) -> Result<(), crate::error::ActorError> {
    let (tx, rx) = oneshot::channel();
    chat_handle
        .sender
        .send(ChatMessage::Leave {
            room_id,
            login: session.login.clone(),
            reply_to: tx,
        })
        .await
        .map_err(|_| crate::error::ActorError::ActorDropped)?;
    rx.await
        .map_err(|_| crate::error::ActorError::ChannelDropped)?
}

async fn send_message(
    chat_handle: &ChatHandle,
    session: &ValidSession,
    room_id: i64,
    content: String,
) -> Result<(), crate::error::ActorError> {
    let (tx, rx) = oneshot::channel();
    chat_handle
        .sender
        .send(ChatMessage::Send {
            login: session.login.clone(),
            room_id,
            content,
            reply_to: tx,
        })
        .await
        .map_err(|_| crate::error::ActorError::ActorDropped)?;
    rx.await
        .map_err(|_| crate::error::ActorError::ChannelDropped)?
}

async fn history(
    chat_handle: &ChatHandle,
    room_id: i64,
    before_id: Option<i64>,
    limit: u32,
) -> Result<ChatEvent, crate::error::ActorError> {
    let (tx, rx) = oneshot::channel();
    chat_handle
        .sender
        .send(ChatMessage::History {
            room_id,
            before_id,
            limit,
            reply_to: tx,
        })
        .await
        .map_err(|_| crate::error::ActorError::ActorDropped)?;
    rx.await
        .map_err(|_| crate::error::ActorError::ChannelDropped)?
}

// ---------------------------------------------------------------------------
// Broadcast fan-in helper
// ---------------------------------------------------------------------------

/// Poll all active broadcast receivers and return the first ready event.
/// Returns `None` only when `subscriptions` is empty (select! needs a branch).
async fn next_broadcast(
    subscriptions: &mut Vec<(i64, broadcast::Receiver<ChatEvent>)>,
) -> Option<(i64, ChatEvent)> {
    if subscriptions.is_empty() {
        // Park forever — tokio::select! will never pick this branch.
        std::future::pending::<Option<(i64, ChatEvent)>>().await
    } else {
        // Poll all receivers; return the first one that fires.
        // We use a simple sequential scan — acceptable for the expected small
        // number of rooms per connection.
        let mut i = 0;
        loop {
            if i >= subscriptions.len() {
                // Nothing ready yet — yield so other tasks can run.
                tokio::task::yield_now().await;
                i = 0;
            }
            let (room_id, rx) = &mut subscriptions[i];
            match rx.try_recv() {
                Ok(event) => return Some((*room_id, event)),
                Err(broadcast::error::TryRecvError::Lagged(n)) => {
                    tracing::warn!("broadcast lagged by {n} for room {room_id}");
                    i += 1;
                }
                Err(broadcast::error::TryRecvError::Closed) => {
                    subscriptions.remove(i);
                    // Don't increment — next element shifted into position i.
                }
                Err(broadcast::error::TryRecvError::Empty) => {
                    i += 1;
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Send helpers
// ---------------------------------------------------------------------------

async fn send_event(
    ws_tx: &mut (impl SinkExt<Message, Error = warp::Error> + Unpin),
    event: &ChatEvent,
) {
    match serde_json::to_string(event) {
        Ok(payload) => {
            if let Err(e) = ws_tx.send(Message::text(payload)).await {
                tracing::warn!("WS send error: {e}");
            }
        }
        Err(e) => tracing::error!("failed to serialize ChatEvent: {e}"),
    }
}

async fn send_error(
    ws_tx: &mut (impl SinkExt<Message, Error = warp::Error> + Unpin),
    reason: String,
) {
    send_event(ws_tx, &ChatEvent::Error { reason }).await;
}
