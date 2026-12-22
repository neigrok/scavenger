-- what decides a purchase, kept for the task that buys: none until its agent says it. Its omissions are what a sceptic
-- found the person's words to ask for beside it, and heard_* how much they had told when it was read against that, as
-- written and beside the finalists
CREATE TABLE purchases (
    task TEXT PRIMARY KEY REFERENCES tasks (id),
    criteria TEXT,
    omissions TEXT NOT NULL,
    heard_written INTEGER NOT NULL,
    heard_finalists INTEGER NOT NULL,
    version INTEGER NOT NULL
);

-- what is known of a model, a trim or a generation, looked up once for every purchase: which offers it covers, and facts
-- with who says them, and what was looked for and nobody says
CREATE TABLE kinds (
    key TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    covers TEXT NOT NULL,
    facts TEXT NOT NULL,
    unfound TEXT NOT NULL,
    version INTEGER NOT NULL
);

-- what came of reading an offer whole, as it was delivered then
CREATE TABLE checks (
    task TEXT NOT NULL REFERENCES tasks (id),
    listing INTEGER NOT NULL,
    order_id TEXT NOT NULL,
    slot INTEGER NOT NULL,
    corrections TEXT NOT NULL,
    doubts TEXT NOT NULL,
    checked_at INTEGER NOT NULL,
    PRIMARY KEY (task, listing)
);

-- what a thing is in typed values, as its counterparty tells it
ALTER TABLE listings ADD COLUMN offer TEXT NOT NULL DEFAULT '{}';

-- prices are read among a purchase's own offers: nobody asks for a market any more
DROP TABLE markets;
DELETE FROM searches WHERE json_extract(sought, '$.kind') = 'market';

-- a report is kept under what it is, words or advice. Picks were judged by needs that are no more: what is left of them
-- is the words they came with
UPDATE reports
SET body = json_object('words', coalesce(json_extract(body, '$.text'), json_extract(body, '$.advice'), ''));
UPDATE answers SET showings = '[]' WHERE showings LIKE '%"pick"%';
