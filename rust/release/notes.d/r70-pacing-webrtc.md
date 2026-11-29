# High-Hz burst pacing and WebRTC transport resilience

- **Smoother high-frame-rate WebRTC pacing.** Browser play's video send queue now scales its UDP pacing batch ceiling to the stream's frame period so high-refresh streams spread packets evenly across each frame.
- **More resilient browser play (WebRTC).** Browser sessions now negotiate transport-wide congestion feedback (`transport-cc`) to adapt video bitrate smoothly under congestion or pacer backlog, wait up to 12 seconds through brief network handovers while accepting client trickle ICE candidates and dual-stack host candidates, and shield the host encoder from slow `/guest` viewers with tighter per-guest queues and exponential keyframe backoff.
