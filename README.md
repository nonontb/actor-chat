# actor-chat

A real-time chat application written in Rust — a workspace of four crates:

| Crate | Role |
|---|---|
| `model` | Shared protocol types (`ClientEvent`, `ChatEvent`, `UserEvent`) |
| `db` | Repository traits + SQLite (sqlx) implementations |
| `server` | HTTP + WebSocket server (warp + tokio) |
| `client` | CLI chat client (`chatter`) |

---

## Prerequisites

| Tool | Version | Install |
|---|---|---|
| Rust | stable ≥ 1.85 | `rustup update stable` |
| sqlx-cli | any | `cargo install sqlx-cli --no-default-features --features sqlite` |
| Podman | any | system package manager (Docker works as a drop-in) |

---

## Build

```bash
cargo build --workspace
```

---

## Run the Server (native)

### 1. Initialise the database

```bash
make setup
```

Creates `./db/blablah.db` and runs all migrations.

### 2. Start the server

```bash
make run
```

Or directly with custom environment variables:

```bash
HOST=127.0.0.1 PORT=8888 DATABASE_URL=sqlite:./db/blablah.db \
  cargo run -p server
```

Expected output:

```
Server running on : http://0.0.0.0::8888
```

### Environment variables

| Variable | Default | Description |
|---|---|---|
| `HOST` | `0.0.0.0` | Bind address |
| `PORT` | `8888` | Listening port |
| `DATABASE_URL` | `sqlite:./db/blablah.db` | SQLite database path |
| `RUST_LOG` | `trace` | Log level (`error`, `warn`, `info`, `debug`, `trace`) |

---

## Run the Server (container)

### Build the image and start

```bash
make docker-up
```

This command:
1. Compiles the `server` binary in release mode for the host architecture
2. Builds the container image
3. Starts the container via `podman compose` (or `docker compose`)

The server is available at **`http://localhost:8888`**.  
The SQLite database is persisted in the named volume `chat_data` across restarts.

### Override the target architecture (cross-compilation)

```bash
make docker-up DOCKER_TARGET_ARCH=aarch64-unknown-linux-gnu
```

> **Podman / Docker**: the Makefile uses `docker` by default. If you use Podman,
> either install the `podman-docker` compatibility shim, or override:
> ```bash
> DOCKER=podman make docker-up
> ```

---

## Run the Client

```bash
./target/debug/client [OPTIONS]
```

### Options

| Flag | Default | Description |
|---|---|---|
| `--host` | `127.0.0.1` | Server host |
| `--port` | `8888` | Server port |
| `--login` | *(required)* | Username |
| `--password` | *(required)* | Password |
| `--room` | *(required)* | Room name to join (created on first join) |
| `--register` | `false` | Create the account before logging in |

### Example: two users chatting

**Terminal A — register and join:**
```bash
./target/debug/client \
  --login alice --password secret123 \
  --room general --register
```

**Terminal B — join the same room:**
```bash
./target/debug/client \
  --login bob --password hunter2 \
  --room general --register
```

Type a message in either terminal — it appears in the other in real time.  
Press `Ctrl+C` to disconnect gracefully (session is logged out, `last_seen_at` is stamped).

---

## Technical Choices

### Protocol — WebSocket + JSON

Communication between client and server goes over a single persistent WebSocket
connection (`GET /ws`), authenticated via a `Bearer` token in the
`Authorization` header. Messages are JSON-encoded using `serde_json`.

```
Client → Server  (ClientEvent)     Server → Client  (ChatEvent)
─────────────────────────────      ────────────────────────────
Join    { room_name }              Joined  { room_id, room_name }
Leave   { room_id }                Left    { room_id }
Message { room_id, content }       Message { id, from, room_id, content, at }
History { room_id, before_id? }    History { room_id, messages[] }
                                   Error   { reason }
```

All messages carry a `"type"` discriminant field (serde tagged enum).

### Persistence — SQLite via sqlx

SQLite was chosen for its zero-dependency deployment. `sqlx` provides
compile-time query verification and a built-in migration runner. The database
file is stored outside the container image in a named volume.

Schema: `users` → `sessions` → `rooms` → `messages` → `room_members`

### Concurrency — Tokio async + actor model

The server is fully asynchronous (`tokio` multi-thread runtime). State is
managed through two long-lived actors, each running in a dedicated `tokio::spawn`
task and receiving commands through an `mpsc` channel:

- **`UserActor`** — authentication: register, login, session validation, logout.
- **`ChatActor`** — messaging: per-room `broadcast` channels for fan-out,
  join/leave lifecycle (find-or-create, delete-if-last-member), history replay
  on reconnect.

Each WebSocket connection spawns a read task (deserialise → send to `ChatActor`)
and drives a `tokio::select!` loop over all `broadcast::Receiver`s the user
has subscribed to.

### Authentication

Passwords are hashed with **bcrypt** (never stored in plain text).  
On login, the server issues a random UUID token stored in the `sessions` table
with a **24-hour TTL**. Every authenticated request validates the token and
its expiry before proceeding.

### Workspace architecture

```
src/
├── model/   # Protocol types — zero external deps besides serde
├── db/      # Repository traits (ports) + Sqlite impl (adapter)
├── server/  # Warp filters, actors, route handlers (infrastructure + interface)
└── client/  # CLI args (clap), HTTP helpers (reqwest), WS tasks (tokio-tungstenite)
```

Domain types live in `model`, persistence abstractions in `db` — neither knows
about `warp`, `tokio`, or any framework detail.

---

## API Reference

| Method | Path | Auth | Description |
|---|---|---|---|
| `GET` | `/health` | ❌ | Liveness check → `OK` |
| `POST` | `/user/register` | ❌ | Create account `{ user_name, login, pwd }` |
| `POST` | `/user/login` | ❌ | Authenticate → `{ login, token }` |
| `POST` | `/user/logout` | ✅ Bearer | Invalidate session |
| `POST` | `/room` | ✅ Bearer | Create room `{ name }` |
| `GET` | `/rooms` | ✅ Bearer | List all rooms |
| `GET` | `/my-rooms` | ✅ Bearer | List rooms the current user has joined |
| `GET` | `/ws` | ✅ Bearer | Upgrade to WebSocket |

---

## Known Limitations

| ID | Description |
|---|---|
| TD-01 | Active WebSocket connections are **not** automatically disconnected when the 24-hour session TTL expires |
| TD-05 | The broadcast fan-in loop uses `tokio::select!` polling — CPU usage may increase under sustained load with many simultaneous rooms |
| TD-06 | The subscriber counter per room is not decremented on raw WebSocket disconnect; it is only decremented on an explicit `Leave` event |
| TD-07 | If a broadcast receiver lags behind, messages are silently dropped; send an explicit `History` request to recover missed messages |
