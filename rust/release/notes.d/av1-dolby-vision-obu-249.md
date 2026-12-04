# AV1 Dolby Vision metadata cleanup
- **AV1 Dolby Vision bitstream cleanup (nightjar#249):** Stopped splicing a redundant HDR10+ T.35 OBU (`0x003C`) ahead of the Dolby Vision RPU T.35 OBU (`0x003B`) on AV1 Dolby Vision streams (both AMD AMF and NVIDIA NVENC) while preserving `0x003B` for Dolby Vision and `0x003C` for non-Dolby Vision HDR10+ streams.
