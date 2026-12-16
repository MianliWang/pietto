### Check late arrivals and retractions

The standalone Linux command [`pietto-import replay-events`](../../tools/pietto-review/STREAM.md)
reviews a finite JSON trace. It shows which arrivals changed the count
for each key and which windows settled under the supplied watermarks.
Windows still open at the end of the file remain pending. Conflicting
IDs, unknown retraction targets and decreasing watermarks reject the trace.
