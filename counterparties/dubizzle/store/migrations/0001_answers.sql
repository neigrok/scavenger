CREATE TABLE IF NOT EXISTS answers (
    order_id TEXT PRIMARY KEY,
    verdict TEXT NOT NULL,
    reason TEXT NOT NULL,
    query TEXT,
    kept_at TEXT NOT NULL
);
