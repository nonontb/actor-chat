#!/usr/bin/env bash
# =============================================================================
# demo.sh — actor-chat tmux demo
#
# Layout (horizontal split):
#   ┌─────────────────────┬────────────────────────┐
#   │      SERVER         │        ALICE           │
#   │                     ├────────────────────────┤
#   │                     │        BOB             │
#   └─────────────────────┴────────────────────────┘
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

DELAY_SHORT=1.5   # pause between lines in the same scene
DELAY_MEDIUM=2.5  # pause between scenes
DELAY_LONG=4      # wait for client WS connection to be ready

# ── Helpers ──────────────────────────────────────────────────────────────────

die() { echo "✗ $*" >&2; exit 1; }

require() {
    command -v "$1" &>/dev/null || die "'$1' not found — $2"
}

send() {
    # send <pane> <text>   — types text into a pane then presses Enter
    tmux send-keys -t "${SESSION}:0.$1" "$2" Enter
}

pause() {
    sleep "${1:-$DELAY_SHORT}"
}

# ── Preflight checks ──────────────────────────────────────────────────────────

require tmux    "install tmux"
require cargo   "install Rust toolchain"

[[ -f "$SERVER_BIN" ]] || die "server binary not found — run: cargo build --workspace"
[[ -f "$CLIENT_BIN" ]] || die "client binary not found — run: cargo build --workspace"

# ── Reset DB (always, every run) ──────────────────────────────────────────────

echo "→ Resetting database…"
mkdir -p "$ROOT/db"
rm -f "$ROOT/db/blablah.db"
DATABASE_URL="$DB_URL" sqlx database create --database-url "$DB_URL" 2>/dev/null || true
DATABASE_URL="$DB_URL" sqlx migrate run --database-url "$DB_URL"
echo "✓ Database ready"

# Kill any existing demo session
tmux kill-session -t "$SESSION" 2>/dev/null || true

# ── Create session + layout ───────────────────────────────────────────────────
#
#  Pane 0 (left)       → SERVER
#  Pane 1 (right-top)  → ALICE
#  Pane 2 (right-bot)  → BOB

tmux new-session  -d -s "$SESSION" -x 220 -y 50

# Split vertically: left = server, right = client area
tmux split-window -h -t "${SESSION}:0.0"

# Split the right side horizontally: top = alice, bottom = bob
tmux split-window -v -t "${SESSION}:0.1"

# Give panes readable names in the status bar
tmux select-pane  -t "${SESSION}:0.0" -T "SERVER"
tmux select-pane  -t "${SESSION}:0.1" -T "ALICE"
tmux select-pane  -t "${SESSION}:0.2" -T "BOB"

tmux set-option   -t "$SESSION" pane-border-status top
tmux set-option   -t "$SESSION" pane-active-border-style fg=green

# ── Pane 0: SERVER — start immediately ───────────────────────────────────────

tmux select-pane -t "${SESSION}:0.0"
send 0 "clear && echo '=== SERVER ===' && DATABASE_URL='$DB_URL' '$SERVER_BIN'"

# ── Orchestration — background subshells run while the user watches ───────────

# Pane 1: ALICE — starts 2s after attach
(
  sleep 2

  send 1 "clear && echo '=== ALICE ==='"
  pause $DELAY_SHORT

  send 1 "'$CLIENT_BIN' --login alice --password al1ce_pw --room general --register"
  pause $DELAY_LONG           # wait for WS join ack + history

  send 1 "Hey everyone! 👋 Come join my new room: alice-friends"
  pause $DELAY_SHORT

  send 1 "I'll be waiting there for you 🚀"
  pause $DELAY_SHORT

  send 1 "/quit"
  pause $DELAY_MEDIUM

  # Alice reconnects to her own room (creates it)
  send 1 "'$CLIENT_BIN' --login alice --password al1ce_pw --room alice-friends"
  pause $DELAY_LONG

  send 1 "Hello alice-friends! 🎉"
) &

# Pane 2: BOB — starts 2s after Alice (4s after attach)
(
  sleep 4

  send 2 "clear && echo '=== BOB ==='"
  pause $DELAY_SHORT

  send 2 "'$CLIENT_BIN' --login bob --password b0b_pw --room general --register"
  pause $DELAY_LONG           # Bob will see Alice's messages as history

  send 2 "ok! joining you there Alice 👍"
  pause $DELAY_SHORT

  send 2 "/quit"
  pause $DELAY_MEDIUM

  # Bob joins alice-friends
  send 2 "'$CLIENT_BIN' --login bob --password b0b_pw --room alice-friends"
  pause $DELAY_LONG

  send 2 "Hello Alice! Great room 🙌"
) &

# ── Attach — user sees the server pane starting up right away ─────────────────

tmux attach-session -t "$SESSION"
