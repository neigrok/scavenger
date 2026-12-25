-- one agent chooses by its own judgement, and nothing is ranked any more: what the ranking worked with goes. What it
-- once advised keeps its words
UPDATE reports
SET body = json_object('words', coalesce(json_extract(body, '$.advice.words'), ''))
WHERE json_type(body, '$.advice') IS NOT NULL;
DROP TABLE purchases;
DROP TABLE kinds;
DROP TABLE checks;
DROP TABLE seller_answers;
