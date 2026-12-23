### Wait for a slow cleanup when a close handle is closed

`SaveCloseHandle.close()` and `RelayCloseHandle.close()` waited one second for
the retried cleanup, so a loaded machine refused them with PIE-R1009
`RUNTIME_CLOSE_UNJOINED` while the cleanup was still at work. They now wait up
to 60 seconds. A cleanup that fails again, or a relay that its sink blocks
again, is refused at once instead of after that second. The handle stays open
after a refusal, as before, and `close()` may be called again.
