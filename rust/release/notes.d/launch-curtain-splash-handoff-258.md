# Launch Curtain splash handoff
- **Launch Curtain lifting early during splash-to-game transitions (nightjar#258):** Read the foreground window and its bounds together so focus shifts between splash and game windows no longer count as a fullscreen frame, and reset the splash settle timer when an earlier splash closes before the game's window opens.
