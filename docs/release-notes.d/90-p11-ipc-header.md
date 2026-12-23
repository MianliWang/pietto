### Decode IPC headers with checked reads

The result reader checks each fixed-width field as it reads the IPC header,
including when it verifies an open stream. Truncated frames retain the
existing `ipc_frame_mismatch` refusal on open. The frame format is unchanged.
