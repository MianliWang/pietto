### Check attribution before deriving module facts

The project builder now propagates errors from the module graph, diagnostic
and resolution checks. It rejects incomplete or substituted evidence without
unwinding from those checks. Successful projects retain the same reference
order, owners and source locations.
