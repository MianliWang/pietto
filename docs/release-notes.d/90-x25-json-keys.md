### Encoding JSON object keys

Pietto reuses string keys when writing JSON and checks the keys before
sorting without building a second list. It also reuses the output buffer
when the JSON text is valid UTF-8. The encoded bytes and the order of
errors stay the same.
