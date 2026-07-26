-- messages
CREATE TABLE messages (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
	room_id     INTEGER NOT NULL,
	login       TEXT    NOT NULL,
	content     TEXT    NOT NULL,
	created_at  TEXT    NOT NULL DEFAULT CURRENT_TIMESTAMP,
	FOREIGN KEY (room_id) REFERENCES rooms(id) ON DELETE CASCADE,
	FOREIGN KEY (login)   REFERENCES users(login) ON DELETE CASCADE

);
