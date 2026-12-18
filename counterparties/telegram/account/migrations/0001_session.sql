-- the account's MTProto session: whoever holds these rows is signed in as the account

CREATE TABLE home_dc (
    only  INTEGER PRIMARY KEY CHECK (only = 1),
    dc_id INTEGER NOT NULL
);

-- a datacenter's address and the authorization key made with it, as JSON
CREATE TABLE dc_options (
    dc_id  INTEGER PRIMARY KEY,
    option TEXT NOT NULL
);

-- what the account knows of a peer to reach it, as JSON, keyed by its Bot API dialog id
CREATE TABLE peers (
    peer_id INTEGER PRIMARY KEY,
    info    TEXT NOT NULL
);

CREATE TABLE updates_state (
    only INTEGER PRIMARY KEY CHECK (only = 1),
    pts  INTEGER NOT NULL,
    qts  INTEGER NOT NULL,
    date INTEGER NOT NULL,
    seq  INTEGER NOT NULL
);

CREATE TABLE channel_states (
    channel_id INTEGER PRIMARY KEY,
    pts        INTEGER NOT NULL
);
