-- what the services asked the operator, each by its asker's own key; its id is made of the two
CREATE TABLE questions (
    id      TEXT PRIMARY KEY,
    asker   TEXT NOT NULL,
    key     TEXT NOT NULL,
    text    TEXT NOT NULL,
    form    TEXT NOT NULL,
    shown   INTEGER,
    state   TEXT NOT NULL CHECK (state IN ('open', 'answered')),
    version INTEGER NOT NULL,
    UNIQUE (asker, key)
);

CREATE INDEX questions_by_message ON questions (shown);

-- what the operator said to each service and it hasn't read, in the order it was said
CREATE TABLE said (
    seq    INTEGER PRIMARY KEY AUTOINCREMENT,
    id     TEXT NOT NULL UNIQUE,
    client TEXT NOT NULL,
    what   TEXT NOT NULL
);

-- the commands the operator may write, each the service's that named it
CREATE TABLE commands (
    name   TEXT PRIMARY KEY,
    client TEXT NOT NULL,
    about  TEXT NOT NULL
);
