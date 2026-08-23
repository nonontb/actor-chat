#!/usr/bin/env bash
# =============================================================================
# demo.sh — actor-chat tmux demo (multi-room)
#
# Layout:
#   ┌──────────────────┬─────────────────────┐
#   │     SERVER       │        ALICE        │
#   │                  ├─────────────────────┤
#   │                  │        BOB          │
#   └──────────────────┴─────────────────────┘
#
# Story:
#   1. Alice registers and joins "general" + "random" at startup (multi-room)
#   2. Bob  registers and joins "general" only
#   3. Alice sends to #general (auto-route), Bob receives it
#   4. Alice sends to #random  (/msg random ...) — Bob does NOT receive it
#   5. Bob uses /join random live — then receives Alice's next message there
#   6. Bob uses /rooms to list his joined rooms
#   7. Both leave cleanly with /quit
#
# Usage:  bash demo.sh
# Prereq: cargo build --workspace && make setup
# =============================================================================

set -euo pipefail

SESSION="actor-chat-demo"
ROOT="$(cd "$(dirname "$0")" && pwd)"
SERVER_BIN="$ROOT/target/debug/server"
CLIENT_BIN="$ROOT/target/debug/client"
DB_URL="sqlite:$ROOT/db/blablah.db"

DELAY_SHORT=1.5
DELAY_MEDIUM=2.5
DELAY_LONG=4      # wait for WS join ack + history replay

# ── Helpers ───────────────────────────────────────────────────────────────────

die()     { echo "✗ $*" >&2; exit 1; }
require() { command -v "$1" &>/dev/null || die "'$1' not found — $2"; }

# send <pane_index> <text>
send()  { tmux send-keys -t "${SESSION}:0.$1" "$2" Enter; }
pause() { sleep "${1:-$DELAY_SHORT}"; }

# wait_server — poll GET /health until 200 or timeout (30s)
wait_server() {
    local url="http://127.0.0.1:8888/health"
    local deadline=$((SECONDS + 30))
    echo "→ Waiting for server to be ready…"
    while (( SECONDS < deadline )); do
        if curl -sf "$url" >/dev/null 2>&1; then
            echo "✓ Server is up"
            return 0
        fi
        sleep 0.5
    done
    die "Server did not become ready within 30 s"
}

# ── Preflight ─────────────────────────────────────────────────────────────────

require tmux  "install tmux"
require cargo "install Rust toolchain"

[[ -f "$SERVER_BIN" ]] || die "server binary not found — run: cargo build --workspace"
[[ -f "$CLIENT_BIN" ]] || die "client binary not found — run: cargo build --workspace"

# ── Reset DB ──────────────────────────────────────────────────────────────────

echo "→ Resetting database…"
mkdir -p "$ROOT/db"
rm -f "$ROOT/db/blablah.db" "$ROOT/db/blablah.db-shm" "$ROOT/db/blablah.db-wal"
DATABASE_URL="$DB_URL" sqlx database create --database-url "$DB_URL" 2>/dev/null || true
DATABASE_URL="$DB_URL" sqlx migrate run    --database-url "$DB_URL"
echo "✓ Database ready"

tmux kill-session -t "$SESSION" 2>/dev/null || true

# ── Layout ────────────────────────────────────────────────────────────────────
#  Pane 0  (left)       → SERVER
#  Pane 1  (right-top)  → ALICE
#  Pane 2  (right-bot)  → BOB

tmux new-session  -d -s "$SESSION" -x 220 -y 55
tmux split-window -h -t "${SESSION}:0.0"
tmux split-window -v -t "${SESSION}:0.1"

tmux select-pane -t "${SESSION}:0.0" -T "SERVER"
tmux select-pane -t "${SESSION}:0.1" -T "ALICE"
tmux select-pane -t "${SESSION}:0.2" -T "BOB"

tmux set-option  -t "$SESSION" pane-border-status top
tmux set-option  -t "$SESSION" pane-active-border-style fg=green

# ── Pane 0: SERVER ────────────────────────────────────────────────────────────

send 0 "clear && echo '=== SERVER ===' && DATABASE_URL='$DB_URL' '$SERVER_BIN'"

# ── Orchestration ─────────────────────────────────────────────────────────────

# ALICE — joins general + random at startup (multi-room)
(
  wait_server

  send 1 "clear && echo '=== ALICE (multi-room demo) ==='"
  pause $DELAY_SHORT

  # --room can be repeated — Alice joins two rooms at startup
  send 1 "'$CLIENT_BIN' --login alice --password al1ce_pw --room general --room random --register"
  pause $DELAY_LONG

  # In two rooms → plain text is ambiguous → must use /msg
  send 1 "/msg general Hey everyone in #general! 👋"
  pause $DELAY_SHORT

  send 1 "/msg random  Secret stuff in #random 🤫"
  pause $DELAY_SHORT

  # Show Alice's current room list
  send 1 "/rooms"
  pause $DELAY_SHORT

  # Wait for Bob to join #random live, then send another message there
  sleep 6

  send 1 "/msg random  Bob joined! Welcome to #random 🎉"
  pause $DELAY_SHORT

  send 1 "/msg general  See you all 👋"
  pause $DELAY_SHORT

  send 1 "/quit"
) &

# BOB — starts in #general only, then joins #random live
(
  wait_server
  sleep 2   # start 2s after Alice so her messages appear as history for Bob

  send 2 "clear && echo '=== BOB (joins second room live) ==='"
  pause $DELAY_SHORT

  send 2 "'$CLIENT_BIN' --login bob --password b0b_pw --room general --register"
  pause $DELAY_LONG

  # Bob only sees Alice's #general message (not #random)
  send 2 "Hey Alice! 👋 — only in #general for now"
  pause $DELAY_MEDIUM

  # Bob joins #random live without reconnecting
  send 2 "/join random"
  pause $DELAY_MEDIUM

  # Now Bob can receive #random broadcasts from Alice
  # Check rooms
  send 2 "/rooms"
  pause $DELAY_SHORT

  send 2 "/msg random  Made it to #random! 🚀"
  pause $DELAY_SHORT

  # Leave #general, stay in #random
  send 2 "/leave general"
  pause $DELAY_SHORT

  send 2 "/rooms"
  pause $DELAY_SHORT

  # Now plain text auto-routes to #random (only one room left)
  send 2 "Only in #random now — plain text auto-routes here"
  pause $DELAY_MEDIUM

  send 2 "/quit"
) &

# ── Attach ────────────────────────────────────────────────────────────────────

tmux attach-session -t "$SESSION"
