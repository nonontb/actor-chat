use model::chat::{ChatEvent, ClientEvent};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use crate::command::{self, Command};
use crate::display;
use crate::room_map::{self, RoomMap};

// ---------------------------------------------------------------------------
// Server event dispatch
// ---------------------------------------------------------------------------

/// Handle one `ChatEvent` received from the server.
/// Returns `true` when the session should end.
pub fn process_server_event(event: ChatEvent, rooms: &RoomMap) -> bool {
    match event {
        ChatEvent::Joined { room_id, room_name } => {
            room_map::on_joined(room_id, room_name, rooms)
        }
        ChatEvent::Left { room_id } => {
            room_map::on_left(room_id, rooms)
        }
        ChatEvent::Message { room_id, from, content, at, .. } => {
            display::print_live(&rooms.read().unwrap(), room_id, &from, &content, &at);
            false
        }
        ChatEvent::History { room_id, messages } => {
            let guard = rooms.read().unwrap();
            for m in messages {
                if let ChatEvent::Message { from, content, at, .. } = m {
                    display::print_history(&guard, room_id, &from, &content, &at);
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

// ---------------------------------------------------------------------------
// User command handlers
// ---------------------------------------------------------------------------

/// Print the list of currently joined rooms, sorted by name.
pub fn cmd_list_rooms(rooms: &RoomMap) {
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
}

/// Send a `Join` event to the server for the given room name.
pub async fn cmd_join(room_name: &str, outbox_tx: &mpsc::Sender<Message>) -> bool {
    if room_name.is_empty() {
        eprintln!("usage: /join <room_name>");
        return false;
    }
    send_event(outbox_tx, ClientEvent::Join { room_name: room_name.to_owned() }).await
}

/// Resolve the room by name then send a `Leave` event.
pub async fn cmd_leave(room_name: &str, rooms: &RoomMap, outbox_tx: &mpsc::Sender<Message>) -> bool {
    if room_name.is_empty() {
        eprintln!("usage: /leave <room_name>");
        return false;
    }
    match room_map::resolve_id(room_name, rooms) {
        Some(id) => send_event(outbox_tx, ClientEvent::Leave { room_id: id }).await,
        None     => { eprintln!("⚠ not a member of room «{room_name}»"); false }
    }
}

/// Resolve the room by name then send a `Message` event.
pub async fn cmd_send(
    room_name: &str,
    content: &str,
    rooms: &RoomMap,
    outbox_tx: &mpsc::Sender<Message>,
) -> bool {
    match room_map::resolve_id(room_name, rooms) {
        Some(id) => send_event(
            outbox_tx,
            ClientEvent::Message { room_id: id, content: content.to_owned() },
        ).await,
        None => { eprintln!("⚠ not a member of room «{room_name}»"); false }
    }
}

/// Send plain text to the only joined room, or error if 0 or 2+ rooms.
pub async fn cmd_send_auto(text: &str, rooms: &RoomMap, outbox_tx: &mpsc::Sender<Message>) -> bool {
    // Extract the needed value then drop the guard before any .await.
    let route = {
        let guard = rooms.read().unwrap();
        match guard.len() {
            0 => None,
            1 => { let (&id, _) = guard.iter().next().unwrap(); Some(Ok(id)) }
            n => Some(Err(n)),
        }
    };

    match route {
        None         => { eprintln!("⚠ not in any room — use /join <room_name> first"); false }
        Some(Err(n)) => { eprintln!("⚠ joined {n} rooms — use /msg <room_name> <text>"); false }
        Some(Ok(id)) => send_event(
            outbox_tx,
            ClientEvent::Message { room_id: id, content: text.to_owned() },
        ).await,
    }
}

// ---------------------------------------------------------------------------
// Input dispatcher
// ---------------------------------------------------------------------------

/// Parse `line` and dispatch to the matching command handler.
/// Returns `true` when the session should end.
pub async fn process_user_input(
    line: &str,
    rooms: &RoomMap,
    outbox_tx: &mpsc::Sender<Message>,
) -> bool {
    match command::parse(line) {
        Command::Quit             => true,
        Command::Help             => { display::print_help(); false }
        Command::ListRooms        => { cmd_list_rooms(rooms); false }
        Command::Join(name)       => cmd_join(name, outbox_tx).await,
        Command::Leave(name)      => cmd_leave(name, rooms, outbox_tx).await,
        Command::Send(room, text) => cmd_send(room, text, rooms, outbox_tx).await,
        Command::Plain(text)      => cmd_send_auto(text, rooms, outbox_tx).await,
        Command::Unknown(_)       => {
            eprintln!("⚠ unknown command — type /help for available commands");
            false
        }
    }
}

// ---------------------------------------------------------------------------
// WS frame helper
// ---------------------------------------------------------------------------

/// Serialize a `ClientEvent` and push it into the outbox channel.
/// Returns `true` if the channel is closed (session should end).
pub async fn send_event(outbox_tx: &mpsc::Sender<Message>, event: ClientEvent) -> bool {
    match serde_json::to_string(&event) {
        Ok(payload) => outbox_tx
            .send(Message::Text(payload.into()))
            .await
            .is_err(),
        Err(e) => { eprintln!("serialize error: {e}"); false }
    }
}
