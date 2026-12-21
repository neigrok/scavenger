-- one agent's transcript and what waits for it: a person's chat, or a task
CREATE TABLE sessions (
    id TEXT PRIMARY KEY,
    person INTEGER NOT NULL,
    chapter INTEGER NOT NULL,
    edition TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('idle', 'working')),
    turn TEXT,
    version INTEGER NOT NULL,
    CHECK ((state = 'working') = (turn IS NOT NULL))
);

CREATE INDEX sessions_by_person ON sessions (person);

-- a session's transcript, appended only by its number; blocks are the API's own, as they came
CREATE TABLE entries (
    session TEXT NOT NULL REFERENCES sessions (id),
    chapter INTEGER NOT NULL,
    number INTEGER NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('user', 'assistant', 'system')),
    blocks TEXT NOT NULL,
    clear_at TEXT CHECK (clear_at IS NULL OR clear_at IN ('next_user_message')),
    PRIMARY KEY (session, number)
);

CREATE INDEX entries_by_chapter ON entries (session, chapter, number);

-- what wakes a session, or waits for its next turn; times are in milliseconds
CREATE TABLE notices (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session TEXT NOT NULL REFERENCES sessions (id),
    text TEXT NOT NULL,
    wakes INTEGER NOT NULL CHECK (wakes IN (0, 1)),
    turn TEXT,
    kept_at INTEGER NOT NULL
);

CREATE INDEX notices_by_session ON notices (session, turn, id);

-- what the chat agent noted about its person, a line each, until it is forgotten
CREATE TABLE facts (
    person INTEGER NOT NULL,
    text TEXT NOT NULL,
    noted_at INTEGER NOT NULL,
    PRIMARY KEY (person, text)
);

CREATE INDEX facts_by_person ON facts (person, noted_at, text);
