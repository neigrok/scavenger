-- A schedule's orders name it as their series. A hand-published order has none.
ALTER TABLE orders ADD COLUMN series uuid REFERENCES schedules;

CREATE INDEX orders_in_series ON orders (series, position) WHERE series IS NOT NULL;

-- The tick looks for running schedules whose next fire time has come.
CREATE INDEX schedules_due ON schedules (next_fire_at) WHERE state = 'running';
