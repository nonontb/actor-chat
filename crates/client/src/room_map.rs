use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// Local session cache: room_id → room_name.
/// Shared between the read task (writes on Joined/Left)
/// and the write task (reads for name resolution).
pub type RoomMap = Arc<RwLock<HashMap<i64, String>>>;

/// Create a new, empty `RoomMap`.
pub fn new() -> RoomMap {
    Arc::new(RwLock::new(HashMap::new()))
}

/// Look up a room_id by name. Returns `None` if the user is not a member.
pub fn resolve_id(name: &str, rooms: &RoomMap) -> Option<i64> {
    rooms
        .read()
        .unwrap()
        .iter()
        .find(|(_, n)| n.as_str() == name)
        .map(|(id, _)| *id)
}

/// Register a newly joined room. Returns `false` — joining never ends the session.
pub fn on_joined(room_id: i64, room_name: String, rooms: &RoomMap) -> bool {
    rooms.write().unwrap().insert(room_id, room_name.clone());
    println!("✓ Joined room «{room_name}» (id={room_id})");
    false
}

/// Unregister a room. Returns `true` (terminate) when the last room has been left.
pub fn on_left(room_id: i64, rooms: &RoomMap) -> bool {
    let name = rooms
        .write()
        .unwrap()
        .remove(&room_id)
        .unwrap_or_else(|| room_id.to_string());
    println!("✓ Left room «{name}»");
    rooms.read().unwrap().is_empty()
}

/// Return all room_ids currently in the map.
pub fn all_ids(rooms: &RoomMap) -> Vec<i64> {
    rooms.read().unwrap().keys().copied().collect()
}
