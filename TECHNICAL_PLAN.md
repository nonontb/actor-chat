# Technical Plan — actor-chat

> Generated: 2026-07-26
> Status: Phase 7 complete — ready for Phase 8 (README)

---

## Decisions Log

| # | Topic | Decision |
|---|---|---|
| 1 | Login response | `UserEvent::Logged { login, token }` struct variant |
| 2 | `Validated` scope | Extracted to internal `ValidSession`, removed from `UserEvent` |
| 3 | Rooms | First-class public entities, `rooms` table, FK by `room_id` |
| 4 | Actor topology | Separate `ChatActor`, `UserActor` stays auth-only |
| 5 | Client | ratatui TUI, fallback to CLI if time runs out |
| 6 | History on connect | Auto-push last 50 + explicit `History` request for pagination |
| 7 | Session expiry | 24h TTL enforced in `has_active_session`, auto-disconnect as debt |
| 8 | Multi-room | Multiple rooms per WS connection, fan-in with `tokio::select!` |
| 9 | Logout | `POST /user/logout` wired to existing `delete_session` |
| 10 | WS encoding | JSON via `serde_json` |
| 11 | Room HTTP handlers | Extended `ChatActor` with `ListRooms`/`ListMyRooms` — no extra actor or DB pool |
| 12 | Room lifecycle | Join = find-or-create + add member; Leave = remove member, delete room + messages if last |
| 13 | Reconnect | WS connect auto-replays missed messages (capped 200) per room via `last_seen_at` |
| 14 | Disconnect | Fire-and-forget `Disconnect` stamps `last_seen_at` for all rooms |
| 15 | History on reconnect | Messages since `last_seen_at`, cap 200 — explicit `History` for pagination |
| 16 | Multi-room per WS | Multiple rooms per connection — beyond spec but kept as extension |
| 10 | WS encoding | JSON via `serde_json` |

---

## Pre-existing Bugs (fix in Phase 1)

| # | File | Bug | Fix |
|---|---|---|---|
| B-01 | `crates/server/src/routes/user.rs` | `verify_password` called with `user.login` instead of `user.password` | `verify_password(user.password.as_str(), pwd.as_str())` | ✅ |
| B-02 | `crates/server/src/routes/user.rs` | `UserEvent::Logged("Token".to_string())` hardcodes the string | `UserEvent::Logged { login, token: session.token }` | ✅ |

---

## File Map

```
actor-chat/
├── migrations/
│   ├── 20240609164000_create_users_table.sql        (unchanged)
│   ├── 20240610165800_create_sessions_table.sql     (unchanged — TTL added in query)
│   ├── 20260726_??????_create_rooms_table.sql        (NEW)
│   └── 20260726_??????_create_messages_table.sql     (NEW)
│
├── crates/
│   ├── model/
│   │   └── src/
│   │       ├── lib.rs                               (add chat module)
│   │       ├── user.rs                              (fix UserEvent, add ValidSession)
│   │       └── chat.rs                              (NEW — ChatIncoming, ChatOutgoing)
│   │
│   ├── db/
│   │   └── src/
│   │       ├── lib.rs                               (add room + message modules)
│   │       ├── room.rs                              (NEW — Room struct + RoomRepository)
│   │       └── message.rs                           (NEW — Message struct + MessageRepository)
│   │
│   ├── server/
│   │   └── src/
│   │       ├── main.rs                              (wire ChatHandle alongside UserHandle)
│   │       ├── error.rs                             (add ChatActor error variants if needed)
│   │       └── routes/
│   │           ├── all.rs                           (add room_route + updated chat_route)
│   │           ├── user.rs                          (fix bugs, add logout route)
│   │           ├── room.rs                          (NEW — POST /room, GET /rooms)
│   │           ├── chat.rs                          (replace echo stub, multi-room WS)
│   │           └── chat_actor.rs                    (NEW — ChatActor + ChatHandle)
│   │
│   └── client/
│       ├── Cargo.toml                               (add ratatui, crossterm, reqwest, tokio-tungstenite)
│       └── src/
│           ├── main.rs                              (app entry — runtime + login flow)
│           ├── app.rs                               (NEW — TUI state machine)
│           ├── ui.rs                                (NEW — ratatui layout + rendering)
│           ├── ws.rs                                (NEW — WS read/write tasks)
│           └── http.rs                              (NEW — login/logout/room HTTP calls)
```

---

## Schema Delta

```sql
-- Migration: create_rooms_table
CREATE TABLE rooms (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT    NOT NULL UNIQUE,
    created_at TEXT    NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- Migration: create_messages_table
CREATE TABLE messages (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    room_id    INTEGER NOT NULL,
    login      TEXT    NOT NULL,
    content    TEXT    NOT NULL,
    created_at TEXT    NOT NULL DEFAULT CURRENT_TIMESTAMP,
    FOREIGN KEY (room_id) REFERENCES rooms(id) ON DELETE CASCADE,
    FOREIGN KEY (login)   REFERENCES users(login) ON DELETE CASCADE
);
```

---

## API Surface

| Method | Path | Auth | Description |
|---|---|---|---|
| `POST` | `/user/register` | ❌ | Register |
| `POST` | `/user/login` | ❌ | Login → `{ login, token }` |
| `POST` | `/user/logout` | ✅ Bearer | Invalidate session |
| `POST` | `/room` | ✅ Bearer | Create room |
| `GET` | `/rooms` | ✅ Bearer | List all rooms |
| `GET` | `/ws` | ✅ Bearer | WebSocket upgrade |
| `GET` | `/health` | ❌ | Health check |

---

## WebSocket Protocol

```rust
// Client → Server
pub enum ChatIncoming {
    Subscribe   { room_id: i64 },
    Unsubscribe { room_id: i64 },
    Send        { room_id: i64, content: String },
    History     { room_id: i64, before_id: Option<i64>, limit: u32 },
}

// Server → Client
pub enum ChatOutgoing {
    Message { id: i64, from: String, room_id: i64, content: String, at: String },
    History { room_id: i64, messages: Vec<ChatOutgoing> },
    Error   { reason: String },
}
```

---

## ChatActor Internals

```
ChatActor {
    listener : mpsc::Receiver<ChatMessage>
    db       : Sqlite
    rooms    : HashMap<i64, broadcast::Sender<ChatOutgoing>>  // per-room fan-out
}

ChatMessage {
    Subscribe   { room_id, reply_to: oneshot → broadcast::Receiver }
    Unsubscribe { room_id }  // client drops receiver, actor cleans up on send error
    SendMessage { login, room_id, content, reply_to }
    GetHistory  { room_id, before_id, limit, reply_to }
}
```

WS write task per connection:
```
Vec<(room_id, broadcast::Receiver<ChatOutgoing>)>
→ loop { tokio::select! over all active receivers }
→ forward to ws_tx
```

---

## Dependency Delta

| Crate | New dep | Justification |
|---|---|---|
| `client` | `tokio-tungstenite` | WS client (uncomment existing) |
| `client` | `reqwest` | Login/logout/rooms HTTP calls |
| `client` | `ratatui` | TUI (uncomment existing) |
| `client` | `crossterm` | ratatui terminal backend |
| `server` | *(none)* | `broadcast` already in `tokio::sync` |
| `model` | *(none)* | new types, no new deps |
| `db` | *(none)* | new trait impls on existing `Sqlite` |

---

## Execution Order

### Phase 1 — Model cleanup + bug fixes ✅
> 🟡 NOTIFY — ~30 min

- [x] Fix `verify_password` field (`user.login` → `user.password`)
- [x] Fix `Logged` event → struct variant `{ login, token }`
- [x] Introduce `ValidSession` internal struct in `model`
- [x] Remove `Validated` variant from `UserEvent`
- [x] Update `with_auth` to return `ValidSession`
- [x] Update `ws_upgrade_handler` param to `ValidSession`

### Phase 2 — Migrations + DB layer ✅
> 🟠 PAUSE — ~60 min — review migrations before running

- [x] `create_rooms_table` migration
- [x] `create_messages_table` migration
- [x] `RoomRepository` trait + `Sqlite` impl
- [x] `MessageRepository` trait + `Sqlite` impl
- [x] Add 24h TTL `WHERE` clause in `has_active_session`

### Phase 3 — UserActor extensions ✅
> 🟡 NOTIFY — ~30 min

- [x] `UserMessage::Logout` variant
- [x] `logout()` method on `UserActor`
- [x] `POST /user/logout` route

### Phase 4 — ChatActor ✅
> 🔴 STOP — ~90 min — main checkpoint

- [x] `ChatMessage` enum → `routes/chat_actor.rs`
- [x] `ChatActor` struct + `run_chat_actor` → `routes/chat_actor.rs`
- [x] `ChatHandle` → `routes/chat_actor.rs`
- [x] Wire `ChatHandle` into `server/main.rs`
- [x] Room broadcast map (`HashMap<i64, (broadcast::Sender<ChatEvent>, usize)>`) with subscriber counter
- [x] Split WS handler: `routes/chat.rs` (WS only) + `routes/chat_actor.rs` (actor only)
- [x] Fix `model/src/chat.rs` — `Join`/`Leave` semantics, `Joined`/`Left` acks, `Error` variant
- [x] `routes/room.rs` — `GET /rooms` (discovery) + `GET /my-rooms` (user's rooms)
- [x] Wire room route into `routes/all.rs`
- [x] `db/src/member.rs` — `RoomMemberRepository` with `add_member`, `remove_member`, `count_members`, `find_rooms_for_user`, `update_last_seen`, `update_last_seen_all`, `get_last_seen`
- [x] `db/src/room.rs` — `delete_room` added
- [x] `db/src/message.rs` — `find_since` added
- [x] Migration `20260809152400_create_room_members_table.sql`

### Phase 5 — WS handler ✅
> 🟠 PAUSE — ~45 min — after actor is stable

- [x] Replace echo stub
- [x] Deserialize `ClientEvent`, dispatch to `ChatActor`
- [x] `tokio::select!` fan-in over active broadcast receivers
- [x] Auto-replay missed messages (since `last_seen_at`, cap 200) on Join + Reconnect
- [x] Explicit `Leave` cleans up receiver + triggers room deletion if last member
- [x] Fire-and-forget `Disconnect` stamps `last_seen_at` on socket close

### Phase 6 — Client CLI ✅
> 🟡 NOTIFY — ~90 min

CLI args: `--host`, `--port`, `--login`, `--password`, `--room`, `--register`

- [x] Update `client/Cargo.toml` — add `clap`, `reqwest`, `tokio-tungstenite`
- [x] `http.rs` — register (explicit `--register` flag), login → token, logout
- [x] `ws.rs` — connect, send `Join`, read/write/pump tasks, send `Leave` on exit
- [x] `main.rs` — parse args, login flow, join room, Ctrl+C → logout

### Phase 7 — Dockerfile + docker-compose ✅
> 🔴 Obligatoire — ~30 min

- [x] `Dockerfile` — multi-stage build (builder + runtime), DB on `/data` volume
- [x] `docker-compose.yml` — server + env vars + named volume for DB persistence

### Phase 8 — README
> 🔴 Obligatoire — ~30 min

- [ ] How to compile and run (server + client)
- [ ] How to run via Docker (`docker compose up`)
- [ ] Technical choices (protocol, persistence, concurrency, extensions)
- [ ] Known limitations

### Phase 9 — cargo fmt + cargo clippy
> 🔴 Obligatoire — ~20 min

- [ ] `cargo fmt --all`
- [ ] `cargo clippy --all -- -D warnings`

### Phase 10 — Tests
> 🟢 AUTO — ~60 min

- [ ] Unit: `hash_password` / `verify_password`
- [ ] Unit: TTL validation logic
- [ ] Integration: register → login → join room → WS send → receive
- [ ] Integration: logout invalidates token

---

## Technical Debt

| ID | Item | Priority |
|---|---|---|
| TD-01 | WS auto-disconnect on session TTL expiry | Medium |
| TD-02 | Room access control / private rooms | Low |
| TD-03 | Offset pagination → cursor-based for message history (`before_id` stub ready) | Low |
| TD-04 | Promote client from CLI fallback to full ratatui TUI | Low |
| TD-05 | `next_broadcast` busy-poll → replace with `tokio_stream::StreamMap` | Medium |
| TD-07 | Broadcast lag silently drops messages — DB fallback via `MessagesSince` not implemented — client can recover via explicit `History` request | Low |
| TD-06 | Subscriber counter not decremented on WS disconnect (only on explicit Leave) | Low |
