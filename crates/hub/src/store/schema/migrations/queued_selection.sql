-- A pending prompt belongs to the choice that preceded the upgrade. Leave the log as it was.
UPDATE chats SET queued = (
    SELECT json_group_array(json_set(item.value, '$.selection',
        json_object('agent', agent, 'model', model, 'effort', effort, 'speed', 'standard')) ORDER BY item.key)
    FROM chat_execution JOIN json_each(chats.queued) AS item
    WHERE chat_id = chats.id
) WHERE queued <> '[]';
