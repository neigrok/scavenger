-- what each person wants, in the order they started it; the broker runs each as a schedule under the same id
CREATE TABLE requests (
    number INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    person INTEGER NOT NULL,
    terms TEXT NOT NULL,
    notes TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('searching', 'paused', 'ended')),
    revision INTEGER NOT NULL,
    runs INTEGER NOT NULL,
    latest_change TEXT NOT NULL CHECK (latest_change IN ('owed', 'taken')),
    version INTEGER NOT NULL
);

CREATE INDEX requests_by_person ON requests (person);
CREATE INDEX requests_owed ON requests (number) WHERE latest_change = 'owed';
