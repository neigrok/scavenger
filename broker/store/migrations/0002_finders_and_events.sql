-- The end of the log. Every write transaction locks event_log's one row first, so writes apply one at a
-- time and each event takes the next seq, with no gaps.
ALTER TABLE event_log ADD COLUMN last_seq bigint NOT NULL DEFAULT 0;

-- data is the event's JSON as clients read it, kept as written.
CREATE TABLE events (
    seq bigint PRIMARY KEY,
    type text NOT NULL,
    at timestamptz NOT NULL,
    data json NOT NULL
);

CREATE INDEX events_by_type ON events (type, seq);

CREATE TABLE finders (
    id text PRIMARY KEY,
    title text NOT NULL,
    description text,
    registered_at timestamptz NOT NULL,
    state text NOT NULL CHECK (state IN ('registered', 'unregistered'))
);

CREATE INDEX finders_in_registration_order ON finders (registered_at, id);
