# Stream startup

- **Faster stream startup on PCs where Steam Streaming Speakers are installed but not enabled.** The host used to reinstall that audio driver and wait up to five seconds for its endpoint on every launch and reconnect; it now installs once when the host starts, and a launch whose install found no endpoint does not repeat it until the host restarts. The host log also names each launch stage separately (app configuration, audio route, app environment, game settings and files, each preparation command, app start) with its time, so a slow launch says which step took the time.
