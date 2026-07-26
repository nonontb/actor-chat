CREATE TABLE room_members (
    room_id      INTEGER NOT NULL,
    login        TEXT    NOT NULL,
    joined_at    TEXT    NOT NULL DEFAULT CURRENT_TIMESTAMP,
    last_seen_at TEXT    NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (room_id, login),
    FOREIGN KEY (room_id) REFERENCES rooms(id) ON DELETE CASCADE,
    FOREIGN KEY (login)   REFERENCES users(login) ON DELETE CASCADE
);
