# HEVC long-term reference rollover
- **Fixed HEVC stream freezes after ~9 minutes on LG webOS TVs.** HEVC streams on AMD with long-term reference recovery now force a fresh keyframe every 30,000 frames so hardware decoders that wrap 16-bit picture order counts do not freeze at 32,768 frames after the last keyframe (#213).
