-- a purchase whose agent chooses by its own judgement: the ads it read whole, and what is worth waking it for while it
-- watches, as a query of its offers with those it found already. A task has a row here or in purchases, or in neither
CREATE TABLE choices (
    task TEXT PRIMARY KEY REFERENCES tasks (id),
    ads_read TEXT NOT NULL,
    wakes_on TEXT,
    version INTEGER NOT NULL
);
