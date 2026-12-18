-- each source of a search is the counterparty it asked: the key is renamed inside the JSON, and nothing else changes
UPDATE errands SET searches = (
    SELECT json_group_array(json_set(search.value, '$.sources', json((
        SELECT json_group_array(
            json_set(json_remove(source.value, '$.finder'), '$.counterparty', source.value ->> '$.finder')
            ORDER BY source.key
        )
        FROM json_each(search.value, '$.sources') AS source
    ))) ORDER BY search.key)
    FROM json_each(errands.searches) AS search
);
