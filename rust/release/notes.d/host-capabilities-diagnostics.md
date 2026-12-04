# Host diagnostics in Native API capabilities
- **Host diagnostics in `/api/native/v1/capabilities` (nightjar#269):** Added optional additive `os`, `gpu`, `gpu_driver`, and `git_commit` fields to `host` so Nightjar's Control Center diagnostics view can display host environment details without affecting older or third-party clients.
