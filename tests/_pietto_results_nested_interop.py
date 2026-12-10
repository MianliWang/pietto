"""Phase71 S11 step facts of a delivered nested result, for the D71.11 rows
campaign (``_pietto_execution_rows_cases``). The S11 copy, lease, C data/stream,
zero-row and IPC-closure groups retired with the private modules."""


def steps(batch_rows, children):
    """S11 step facts of a delivered result: k+1 suffix slices of each k-row
    batch, owned and leased; every entry equal; child rows as counted."""
    return dict(
        rows=batch_rows,
        children=children,
        import_batch=[len(batch_rows), []],
        slices=[sum(2 * (k + 1) for k in batch_rows), {}],
        streams={
            name: ["CLOSED", True, children]
            for name in ("import_stream", "manage_stream")
        },
    )
