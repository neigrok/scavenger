-- what an offer's seller answered its person, for one variable, in the words they passed it on in
CREATE TABLE seller_answers (
    task TEXT NOT NULL REFERENCES tasks (id),
    listing INTEGER NOT NULL,
    variable TEXT NOT NULL,
    value TEXT NOT NULL,
    says TEXT NOT NULL,
    told_at INTEGER NOT NULL,
    PRIMARY KEY (task, listing, variable)
);
