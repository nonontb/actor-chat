use std::collections::HashMap;

/// Format a room label for display, e.g. `[#general]` or `[room:3]` as fallback.
pub fn room_label(rooms: &HashMap<i64, String>, room_id: i64) -> String {
    rooms
        .get(&room_id)
        .map(|n| format!("[#{n}]"))
        .unwrap_or_else(|| format!("[room:{room_id}]"))
}

pub fn print_live(rooms: &HashMap<i64, String>, room_id: i64, from: &str, content: &str, at: &str) {
    println!("{} [{at}] {from}: {content}", room_label(rooms, room_id));
}

pub fn print_history(rooms: &HashMap<i64, String>, room_id: i64, from: &str, content: &str, at: &str) {
    println!("{} [history][{at}] {from}: {content}", room_label(rooms, room_id));
}

pub fn print_help() {
    println!("Commands:");
    println!("  /rooms                — list joined rooms");
    println!("  /join <room>          — join a room");
    println!("  /leave <room>         — leave a room");
    println!("  /msg <room> <text>    — send to a specific room");
    println!("  /quit                 — disconnect and exit");
    println!("  <text>                — send to the only joined room (if exactly one)");
}
