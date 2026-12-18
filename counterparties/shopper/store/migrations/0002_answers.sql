-- a message waits while no answer reads it, so each person's answered marks become the answer they were sent
CREATE TABLE answers (
    person INTEGER NOT NULL,
    answering INTEGER NOT NULL,
    text TEXT NOT NULL,
    delivery TEXT NOT NULL CHECK (delivery IN ('unsent', 'sent')),
    PRIMARY KEY (person, answering)
);

INSERT INTO answers (person, answering, text, delivery)
SELECT
    person,
    MAX(number),
    'Hi! I''m the shopper, and I''m only starting: soon you''ll tell me what you want, and I''ll look for it.',
    'sent'
FROM messages
WHERE state = 'answered'
GROUP BY person;

ALTER TABLE messages DROP COLUMN state;
