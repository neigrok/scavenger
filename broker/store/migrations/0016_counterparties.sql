-- Seekers and finders are one kind of client now, a counterparty: whoever publishes an order owns it, and
-- whoever registers takes the orders offered to it.
ALTER TABLE finders RENAME TO counterparties;
ALTER SEQUENCE finders_position_seq RENAME TO counterparties_position_seq;
ALTER INDEX finders_pkey RENAME TO counterparties_pkey;
ALTER INDEX finders_position_key RENAME TO counterparties_position_key;
ALTER TABLE counterparties RENAME CONSTRAINT finders_state_check TO counterparties_state_check;
ALTER TABLE counterparties RENAME CONSTRAINT finders_id_not_null TO counterparties_id_not_null;
ALTER TABLE counterparties RENAME CONSTRAINT finders_title_not_null TO counterparties_title_not_null;
ALTER TABLE counterparties
    RENAME CONSTRAINT finders_registered_at_not_null TO counterparties_registered_at_not_null;
ALTER TABLE counterparties RENAME CONSTRAINT finders_state_not_null TO counterparties_state_not_null;
ALTER TABLE counterparties
    RENAME CONSTRAINT finders_position_not_null TO counterparties_position_not_null;

ALTER TABLE orders RENAME COLUMN seeker TO owner;
ALTER TABLE orders RENAME CONSTRAINT orders_seeker_not_null TO orders_owner_not_null;
ALTER INDEX orders_by_seeker RENAME TO orders_by_owner;

ALTER TABLE schedules RENAME COLUMN seeker TO owner;
ALTER TABLE schedules RENAME CONSTRAINT schedules_seeker_not_null TO schedules_owner_not_null;
ALTER INDEX schedules_by_seeker RENAME TO schedules_by_owner;

ALTER TABLE offers RENAME COLUMN finder TO counterparty;
ALTER TABLE offers RENAME CONSTRAINT offers_finder_not_null TO offers_counterparty_not_null;
ALTER TABLE offers RENAME CONSTRAINT offers_finder_fkey TO offers_counterparty_fkey;
ALTER INDEX offers_by_finder RENAME TO offers_by_counterparty;

ALTER TABLE reservations RENAME COLUMN finder TO counterparty;
ALTER TABLE reservations
    RENAME CONSTRAINT reservations_finder_not_null TO reservations_counterparty_not_null;
ALTER TABLE reservations
    RENAME CONSTRAINT reservations_order_id_finder_fkey TO reservations_order_id_counterparty_fkey;

ALTER INDEX findings_by_finder RENAME TO findings_by_counterparty;

-- The log reads as clients read it from now on. An order's content and a schedule's template are kept as
-- written, and the owner comes before them, so only the first "seeker" key of those events is the owner's.
-- The other events hold no JSON but their own, where a quote inside a string is escaped.
UPDATE events SET type = 'counterparty.registered' WHERE type = 'finder.registered';
UPDATE events SET type = 'counterparty.unregistered' WHERE type = 'finder.unregistered';

UPDATE events
SET data = regexp_replace(data::text, '"seeker":', '"owner":')::json
WHERE type IN ('order.published', 'schedule.changed');

UPDATE events
SET data = regexp_replace(
        regexp_replace(data::text, '(?<!\\)"finder":', '"counterparty":', 'g'),
        '(?<!\\)"seeker":', '"owner":', 'g'
    )::json
WHERE type IN ('offer.answered', 'offer.looked', 'slots.reserved', 'slot.released', 'finding.posted');

UPDATE events
SET size = octet_length(data::text)
WHERE type IN (
    'order.published', 'schedule.changed', 'offer.answered', 'offer.looked', 'slots.reserved',
    'slot.released', 'finding.posted'
);
