### Indexing project SQL requirements

Pietto now builds project SQL requirement indexes without copying each
entry's keys into temporary lists. Each index still lists entries in plan
order and counts a repeated key only once per entry.
