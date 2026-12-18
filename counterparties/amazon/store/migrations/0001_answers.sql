CREATE TABLE answers (
    order_id TEXT PRIMARY KEY,
    verdict  TEXT NOT NULL CHECK (verdict IN ('yes', 'no')),
    reason   TEXT NOT NULL,
    query    TEXT,
    kept_at  TEXT NOT NULL,
    CHECK ((verdict = 'yes') = (query IS NOT NULL))
);

CREATE TABLE remembered_answers (
    model  TEXT NOT NULL,
    prompt TEXT NOT NULL,
    answer TEXT NOT NULL,
    PRIMARY KEY (model, prompt)
);
