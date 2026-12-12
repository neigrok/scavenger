-- A slot's files. Names live only here, never in the file store, which knows a file by its id. folded_name
-- is the name in lower case, so names in one slot are unique ignoring case. A file replaced, removed, or
-- left in a slot that closed without becoming ready is discarded: it leaves its slot at once, and the tick
-- deletes its bytes from the file store, then its row.
CREATE TABLE slot_files (
    file_id uuid PRIMARY KEY,
    order_id uuid NOT NULL,
    n bigint NOT NULL,
    name text NOT NULL CHECK (octet_length(name) BETWEEN 1 AND 1024),
    folded_name text NOT NULL,
    media_type text NOT NULL,
    size bigint NOT NULL CHECK (size >= 0),
    sha256 text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    uploaded_at timestamptz NOT NULL,
    discarded_at timestamptz,
    FOREIGN KEY (order_id, n) REFERENCES slots
);

CREATE UNIQUE INDEX slot_files_by_name ON slot_files (order_id, n, folded_name) WHERE discarded_at IS NULL;
CREATE INDEX slot_files_discarded ON slot_files (discarded_at) WHERE discarded_at IS NOT NULL;
