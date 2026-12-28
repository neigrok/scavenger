CREATE TABLE orders (
    number INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    content TEXT NOT NULL,
    placed_at TEXT NOT NULL,
    active_until TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('unconfirmed', 'active', 'expired', 'cancelled', 'not_held')),
    sources TEXT NOT NULL,
    findings_read INTEGER NOT NULL,
    findings_posted INTEGER NOT NULL,
    checked_at TEXT,
    version INTEGER NOT NULL
) STRICT;

-- one ad of one source, however often it is found
CREATE TABLE items (
    number INTEGER PRIMARY KEY,
    source TEXT NOT NULL,
    name TEXT NOT NULL,
    observed_at TEXT NOT NULL,
    seen INTEGER,
    version INTEGER NOT NULL,
    UNIQUE (source, name)
) STRICT;

-- what an ad said, a row each time it said something else; a cursor is one of these numbers
CREATE TABLE tellings (
    number INTEGER PRIMARY KEY,
    item INTEGER NOT NULL REFERENCES items (number),
    order_id TEXT NOT NULL,
    slot INTEGER NOT NULL,
    observed_at TEXT NOT NULL,
    title TEXT NOT NULL,
    url TEXT,
    listed TEXT NOT NULL
) STRICT;

CREATE INDEX tellings_by_item ON tellings (item, number);

CREATE TABLE order_items (
    order_number INTEGER NOT NULL REFERENCES orders (number),
    item INTEGER NOT NULL REFERENCES items (number),
    PRIMARY KEY (order_number, item)
) STRICT, WITHOUT ROWID;

CREATE VIEW whole_items AS
SELECT
    items.number,
    items.source,
    items.name,
    items.observed_at,
    items.seen,
    items.version,
    (SELECT max(tellings.number) FROM tellings WHERE tellings.item = items.number) AS latest,
    (
        SELECT json_group_array(
            json_object(
                'number', tellings.number,
                'order_id', tellings.order_id,
                'slot', tellings.slot,
                'observed_at', tellings.observed_at,
                'title', tellings.title,
                'url', tellings.url,
                'listed', json(tellings.listed)
            )
        )
        FROM tellings
        WHERE tellings.item = items.number
    ) AS tellings,
    (
        SELECT json_group_array(order_items.order_number)
        FROM order_items
        WHERE order_items.item = items.number
    ) AS orders
FROM items;
