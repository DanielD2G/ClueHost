# High-Hz burst pacing and WebRTC transport resilience

- **Smoother high-frame-rate WebRTC pacing.** Browser play's video send queue now scales its UDP pacing batch ceiling to the stream's frame period so high-refresh streams spread packets evenly across each frame.
- **More resilient browser play (WebRTC).** Browser sessions now negotiate transport-wide congestion feedback (`transport-cc`) to adapt video bitrate smoothly under loss, NACKs, or pacer backlog, extend the brief-network-handover grace window to 12 seconds while accepting client trickle ICE candidates, and shield the host encoder from slow `/guest` viewers with tighter 2-frame per-guest send queues.
