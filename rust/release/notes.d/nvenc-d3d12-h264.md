# Encoders
- **H.264 streams open on the D3D12 encoder again.** The compute-queue device refused every H.264 session with "Encode Width / Height is greater than MaxWidth / MaxHeight", and the encoder quietly fell back to the slower D3D11 path; sessions now carry the maximum encode extent NVIDIA's own sample sets, for every codec, so H.264 opens on D3D12 like HEVC and AV1 do.
