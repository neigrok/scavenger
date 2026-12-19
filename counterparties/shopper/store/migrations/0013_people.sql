-- everyone who wrote to the shopper: the people listed in its config are let in, anyone else asks the owner first
CREATE TABLE people (
    telegram INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    username TEXT,
    access TEXT NOT NULL CHECK (access IN ('asked', 'let_in', 'turned_away')),
    greeting TEXT,
    version INTEGER NOT NULL
);
