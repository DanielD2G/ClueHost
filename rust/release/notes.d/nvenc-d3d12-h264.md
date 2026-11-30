# Encoders
- **H.264 streams open on the D3D12 encoder again.** The compute-queue device refused every H.264 session with "Encode Width / Height is greater than MaxWidth / MaxHeight" and fell back to the D3D11 encoder; sessions now set the maximum encode extent for every codec so H.264 opens on D3D12 like HEVC and AV1 do.
