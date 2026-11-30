# Game settings after a host crash

- **A game a crash left running can be quit from a device.** After the host stopped mid-stream, a game with per-device settings files kept running with the previous device's files still swapped in, and every launch was refused. The host now recognizes that game when it starts as the running game: devices list it and can quit it, and the files go back once it closes. A process whose id now belongs to another program is never taken for the game.
