# Testing Guide — actor-chat

> Step-by-step tutorial to verify the server and client work correctly.  
> All commands run from the **repository root**.

---

## Prerequisites

| Tool | Version | Notes |
|---|---|---|
| Rust / Cargo | 1.85+ | `rustup update stable` |
| sqlx-cli | any | `cargo install sqlx-cli --no-default-features --features sqlite` |
| curl | any | available on all UNIX systems |

---

## 1 — Build

```bash
cargo build --workspace
```

Expected: `Finished dev profile` with no errors.

---

## 2 — Initialize the database

```bash
make setup
```

Creates `./db/blablah.db` and runs all migrations.  
Expected output: `✓ Database ready at ./db/blablah.db`

---

## 3 — Start the server

```bash
./target/debug/server
```

Expected output:
```
Server running on : http://0.0.0.0::8888
```

> Keep this terminal open. Open new terminals for the steps below.

---

## 4 — Health check

```bash
curl http://localhost:8888/health
```

Expected: `OK`

---

## 5 — Register two users

```bash
# Terminal B
curl -s -X POST http://localhost:8888/user/register \
  -H "Content-Type: application/json" \
  -d '{"user_name":"Alice","login":"alice","pwd":"secret123"}'

curl -s -X POST http://localhost:8888/user/register \
  -H "Content-Type: application/json" \
  -d '{"user_name":"Bob","login":"bob","pwd":"hunter2"}'
```

Expected (both):
```json
{"Registered":{"display_name":"Alice","user_name":"alice"}}
{"Registered":{"display_name":"Bob","user_name":"bob"}}
```

---

## 6 — Login and capture tokens

```bash
ALICE_TOKEN=$(curl -s -X POST http://localhost:8888/user/login \
  -H "Content-Type: application/json" \
  -d '{"login":"alice","pwd":"secret123"}' \
  | python3 -c "import sys,json; print(json.load(sys.stdin)['Logged']['token'])")

BOB_TOKEN=$(curl -s -X POST http://localhost:8888/user/login \
  -H "Content-Type: application/json" \
  -d '{"login":"bob","pwd":"hunter2"}' \
  | python3 -c "import sys,json; print(json.load(sys.stdin)['Logged']['token'])")

echo "Alice: $ALICE_TOKEN"
echo "Bob:   $BOB_TOKEN"
```

Expected: two UUID strings.

**Bad password must be rejected (401):**

```bash
curl -s -w " → HTTP %{http_code}" -X POST http://localhost:8888/user/login \
  -H "Content-Type: application/json" \
  -d '{"login":"alice","pwd":"wrong"}'
```

Expected: `HTTP 401`

---

## 7 — Room management

```bash
# List rooms — empty initially
curl -s -H "Authorization: Bearer $ALICE_TOKEN" \
  http://localhost:8888/rooms
# → []

# Create room "general" (alice becomes a member)
curl -s -X POST http://localhost:8888/room \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer $ALICE_TOKEN" \
  -d '{"name":"general"}'
# → {"id":1,"name":"general","created_at":""}

# List all rooms — bob can discover it
curl -s -H "Authorization: Bearer $BOB_TOKEN" \
  http://localhost:8888/rooms
# → [{"id":1,"name":"general","created_at":"..."}]

# Alice's rooms (only rooms she joined)
curl -s -H "Authorization: Bearer $ALICE_TOKEN" \
  http://localhost:8888/my-rooms
# → [{"id":1,"name":"general","created_at":"..."}]
```

---

## 8 — WebSocket chat (CLI client)

Open **two separate terminals** and run each command simultaneously.

**Terminal B — Alice:**

```bash
./target/debug/client \
  --login alice --password secret123 \
  --room general
```

**Terminal C — Bob:**

```bash
./target/debug/client \
  --login bob --password hunter2 \
  --room general
```

> Both clients connect, join `general`, and print incoming messages.  
> Type a message in Alice's terminal → it appears in Bob's terminal, and vice-versa.  
> Press `Ctrl+C` to disconnect (stamps `last_seen_at`, enables reconnect replay).

**First-time registration** (combine `--register`):

```bash
./target/debug/client \
  --login charlie --password pass123 \
  --room general \
  --register
```

---

## 9 — Reconnect and missed-message replay

1. Alice sends a message, then disconnects (`Ctrl+C`).
2. Bob sends two messages while Alice is offline.
3. Alice reconnects with the same command as in step 8.

Expected: Alice immediately receives the two messages Bob sent while she was away  
(capped at 200 messages, served from DB on reconnect).

---

## 10 — Logout

```bash
curl -s -o /dev/null -w "HTTP %{http_code}" \
  -X POST http://localhost:8888/user/logout \
  -H "Authorization: Bearer $ALICE_TOKEN"
# → HTTP 200

# Token is now invalid
curl -s -o /dev/null -w "HTTP %{http_code}" \
  -H "Authorization: Bearer $ALICE_TOKEN" \
  http://localhost:8888/rooms
# → HTTP 401
```

---

## 11 — Run via Docker

```bash
# Build image and start server
make docker-up

# Server is available on port 8888 — run steps 4–10 as above
```

Data is persisted in a named Docker volume (`actor-chat-db`).

---

## 12 — Automated scenario

The full scenario (steps 4–10) is scripted and can be run in one command:

```bash
bash /tmp/run_scenario.sh
```

Expected final output:
```
🎉  ALL TESTS PASSED
```

---

## Known limitations

| ID | Item |
|---|---|
| TD-01 | WebSocket connections are **not** auto-disconnected when the 24h session TTL expires |
| TD-05 | Broadcast fan-in uses a busy-poll loop — high CPU under sustained load with many rooms |
| TD-07 | If a broadcast receiver lags badly, messages are silently dropped; use an explicit `History` request to recover |
| TD-06 | Subscriber counter is not decremented on raw WS disconnect (only on explicit `Leave`) |
