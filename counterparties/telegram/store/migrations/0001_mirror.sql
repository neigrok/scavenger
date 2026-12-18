CREATE TABLE chats (
    id       INTEGER PRIMARY KEY,
    username TEXT NOT NULL UNIQUE,
    title    TEXT NOT NULL,
    history  TEXT NOT NULL CHECK (history IN ('walking', 'complete')),
    -- the newest post up to which nothing is missing
    caught_up INTEGER
);

-- times are unix seconds, as Telegram gives them
CREATE TABLE posts (
    row_id         INTEGER PRIMARY KEY,
    chat_id        INTEGER NOT NULL,
    number         INTEGER NOT NULL,
    posted_at      INTEGER NOT NULL,
    sender_id      INTEGER,
    sender_name    TEXT,
    text           TEXT NOT NULL,
    reply_to       INTEGER,
    forwarded_from TEXT,
    edited_at      INTEGER,
    media          TEXT CHECK (media IN ('photo', 'video', 'document', 'other')),
    album_id       INTEGER,
    deleted_at     INTEGER,
    UNIQUE (chat_id, number)
);

CREATE INDEX posts_by_time ON posts (posted_at);

CREATE INDEX posts_by_album ON posts (chat_id, album_id) WHERE album_id IS NOT NULL;

CREATE VIRTUAL TABLE posts_fts USING fts5 (
    text,
    content = 'posts',
    content_rowid = 'row_id',
    tokenize = 'unicode61'
);

CREATE TRIGGER posts_inserted AFTER INSERT ON posts BEGIN
    INSERT INTO posts_fts (rowid, text) VALUES (new.row_id, new.text);
END;

CREATE TRIGGER posts_updated AFTER UPDATE ON posts BEGIN
    INSERT INTO posts_fts (posts_fts, rowid, text) VALUES ('delete', old.row_id, old.text);
    INSERT INTO posts_fts (rowid, text) VALUES (new.row_id, new.text);
END;

CREATE TRIGGER posts_deleted AFTER DELETE ON posts BEGIN
    INSERT INTO posts_fts (posts_fts, rowid, text) VALUES ('delete', old.row_id, old.text);
END;

-- the reading of a post's latest revision; items are JSON
CREATE TABLE ads (
    chat_id   INTEGER NOT NULL,
    number    INTEGER NOT NULL,
    posted_at INTEGER NOT NULL,
    revision  INTEGER NOT NULL,
    kind      TEXT NOT NULL CHECK (kind IN ('sale', 'wanted', 'other')),
    items     TEXT NOT NULL,
    record    TEXT NOT NULL,
    PRIMARY KEY (chat_id, number)
);

CREATE INDEX ads_by_time ON ads (posted_at);

-- a yes keeps its query as JSON, to go on matching after a restart
CREATE TABLE answers (
    order_id TEXT PRIMARY KEY,
    verdict  TEXT NOT NULL CHECK (verdict IN ('yes', 'no')),
    reason   TEXT NOT NULL,
    query    TEXT,
    kept_at  INTEGER NOT NULL,
    CHECK ((verdict = 'yes') = (query IS NOT NULL))
);
