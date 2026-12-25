-- an advice is its agent's own words and the numbers of the offers it tells of, with no card for each
UPDATE reports
SET body = json_set(
    body,
    '$.pick.offers',
    json((SELECT json_group_array(json_extract(value, '$.listing')) FROM json_each(reports.body, '$.pick.offers')))
)
WHERE json_type(body, '$.pick') IS NOT NULL;
