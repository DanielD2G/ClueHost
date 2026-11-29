## desktop
- Fixed Balanced V-Sync no-wait pacing ratcheting its per-present wait upward during brief bursts and staying stuck long (including on Linux/Steam Deck EGL): the hold now cools down between widen steps, starts a fresh recovery window after widening, shortens back down faster (and logs when it does), and Linux EGL no-wait sleeps no longer oversleep past overdue swap completions.
