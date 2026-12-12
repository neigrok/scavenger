-- The log's identity: one row, made at random when the database is created. Every transaction that
-- writes events locks this row first, so events commit in seq order.
CREATE TABLE event_log (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    id uuid NOT NULL DEFAULT gen_random_uuid()
);

INSERT INTO event_log DEFAULT VALUES;
