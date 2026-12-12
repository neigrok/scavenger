-- A schedule publishes an order at each fire time of its cron. template is the order content as the seeker
-- sent it, and template_canonical the same JSON compared by meaning, as for orders. A running schedule
-- holds its next fire time; a paused or ended one holds none. Schedules are never deleted: an ended one is
-- kept, so the series of its orders still resolves.
CREATE TABLE schedules (
    id uuid PRIMARY KEY,
    position bigint GENERATED ALWAYS AS IDENTITY UNIQUE,
    seeker text NOT NULL,
    template json NOT NULL,
    template_canonical text NOT NULL,
    cron text NOT NULL,
    active_for bigint NOT NULL CHECK (active_for >= 60),
    state text NOT NULL CHECK (state IN ('running', 'paused', 'ended')),
    next_fire_at timestamptz,
    current_order uuid REFERENCES orders,
    last_error text,
    CHECK ((state = 'running') = (next_fire_at IS NOT NULL))
);

CREATE INDEX schedules_by_seeker ON schedules (seeker, position);
