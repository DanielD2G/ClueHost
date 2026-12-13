// Optional Windows x64 adapter. Keep C++ ownership and Vulkan objects inside the DLL.
#include <d3d11.h>
#include <d3dcompiler.h>
#include <wrl/client.h>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include "stream.hpp"

using Microsoft::WRL::ComPtr;
using namespace vbc2;
using namespace std::chrono_literals;

namespace {
void check(HRESULT hr) {
    if (FAILED(hr)) throw std::runtime_error("D3D11 conversion failed");
}

// One worker writes four luma samples in each of two rows and two UV pairs.
// Sample at output pixel centers, including when the capture has to be scaled.
constexpr char convert[] = R"(
Texture2D<float4> source : register(t0);
SamplerState linearClamp : register(s0);
RWByteAddressBuffer nv12 : register(u0);
float y(float3 c) { return dot(c, float3(0.2126, 0.7152, 0.0722)); }
uint luma(float3 c) { return (uint)round(16 + 219 * y(c)); }
float3 pixel(uint2 pos) {
    return saturate(source.SampleLevel(linearClamp, (pos + 0.5) / float2(VISIBLE_W,VISIBLE_H), 0).rgb);
}
[numthreads(8,8,1)]
void main(uint3 tid : SV_DispatchThreadID) {
    uint2 p = tid.xy * uint2(4,2);
    uint top = 0, bottom = 0, chroma = 0;
    [unroll] for (uint k = 0; k < 4; k += 2) {
        uint2 q = p + uint2(k,0);
        float3 a = pixel(q), b = pixel(q + uint2(1,0));
        float3 c = pixel(q + uint2(0,1)), d = pixel(q + uint2(1,1));
        top |= (luma(a) | (luma(b) << 8)) << (k*8);
        bottom |= (luma(c) | (luma(d) << 8)) << (k*8);
        float3 avg = (a+b+c+d) * 0.25;
        uint2 uv = (uint2)round(128 + 224 * (avg.br - y(avg)) / float2(1.8556, 1.5748));
        chroma |= (uv.x | (uv.y << 8)) << (k*8);
    }
    nv12.Store(p.y*PITCH+p.x, top);
    nv12.Store((p.y+1)*PITCH+p.x, bottom);
    nv12.Store((ROWS+tid.y)*PITCH+p.x, chroma);
})";

struct Session {
    Profile profile;
    Engine vk;
    StreamEncoder encoder{vk};
    Buffer slot{};
    unsigned missed = 0;
    bool pendingRefresh = false;
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> immediate, deferred;
    ComPtr<ID3D11Buffer> converted, staging;
    ComPtr<ID3D11Texture2D> image;
    ComPtr<ID3D11ShaderResourceView> pixels;
    ComPtr<ID3D11UnorderedAccessView> output;
    ComPtr<ID3D11ComputeShader> shader;
    ComPtr<ID3D11SamplerState> sampler;

    Session(const wchar_t* dir, Profile p): profile(p), vk(p) {
        vk.open(dir);
        slot = vk.upload(std::vector<uint8_t>(profile.rawSize()));
    }

    void setup(ID3D11Device* gpu, D3D11_TEXTURE2D_DESC desc) {
        device = gpu;
        gpu->GetImmediateContext(immediate.ReleaseAndGetAddressOf());
        check(gpu->CreateDeferredContext(0, deferred.ReleaseAndGetAddressOf()));
        desc.Usage = D3D11_USAGE_DEFAULT;
        desc.BindFlags = D3D11_BIND_SHADER_RESOURCE;
        desc.MiscFlags = desc.CPUAccessFlags = 0;
        check(gpu->CreateTexture2D(&desc, nullptr, image.ReleaseAndGetAddressOf()));
        check(gpu->CreateShaderResourceView(image.Get(), nullptr, pixels.ReleaseAndGetAddressOf()));
        D3D11_BUFFER_DESC buffer{};
        buffer.ByteWidth = profile.rawSize();
        buffer.BindFlags = D3D11_BIND_UNORDERED_ACCESS;
        buffer.MiscFlags = D3D11_RESOURCE_MISC_BUFFER_ALLOW_RAW_VIEWS;
        check(gpu->CreateBuffer(&buffer, nullptr, converted.ReleaseAndGetAddressOf()));
        D3D11_UNORDERED_ACCESS_VIEW_DESC view{};
        view.Format = DXGI_FORMAT_R32_TYPELESS;
        view.ViewDimension = D3D11_UAV_DIMENSION_BUFFER;
        view.Buffer.NumElements = profile.rawSize() / 4;
        view.Buffer.Flags = D3D11_BUFFER_UAV_FLAG_RAW;
        check(gpu->CreateUnorderedAccessView(converted.Get(), &view, output.ReleaseAndGetAddressOf()));
        buffer.BindFlags = buffer.MiscFlags = 0;
        buffer.Usage = D3D11_USAGE_STAGING;
        buffer.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
        check(gpu->CreateBuffer(&buffer, nullptr, staging.ReleaseAndGetAddressOf()));
        D3D11_SAMPLER_DESC sample{};
        sample.AddressU = sample.AddressV = sample.AddressW = D3D11_TEXTURE_ADDRESS_CLAMP;
        sample.Filter = D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT;
        sample.MaxAnisotropy = 1;
        sample.ComparisonFunc = D3D11_COMPARISON_NEVER;
        check(gpu->CreateSamplerState(&sample, sampler.ReleaseAndGetAddressOf()));
        ComPtr<ID3DBlob> binary;
        auto widthText=std::to_string(profile.width), heightText=std::to_string(profile.height);
        auto pitchText=std::to_string(profile.stride), rowsText=std::to_string(profile.rows);
        const D3D_SHADER_MACRO sizes[]={{"VISIBLE_W",widthText.c_str()},{"VISIBLE_H",heightText.c_str()},
            {"PITCH",pitchText.c_str()},{"ROWS",rowsText.c_str()},{nullptr,nullptr}};
        check(D3DCompile(convert, sizeof(convert)-1, nullptr, sizes, nullptr, "main",
                         "cs_5_0", D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &binary, nullptr));
        check(gpu->CreateComputeShader(binary->GetBufferPointer(), binary->GetBufferSize(),
                                       nullptr, shader.ReleaseAndGetAddressOf()));
    }

    bool upload(ID3D11Texture2D* src) {
        D3D11_TEXTURE2D_DESC desc{}, old{};
        src->GetDesc(&desc);
        if (desc.MipLevels != 1 || desc.ArraySize != 1 || desc.SampleDesc.Count != 1 ||
            (desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM && desc.Format != DXGI_FORMAT_R8G8B8A8_UNORM))
            throw std::runtime_error("VBC2 requires an 8-bit SDR capture");
        ComPtr<ID3D11Device> gpu;
        src->GetDevice(&gpu);
        if (image) image->GetDesc(&old);
        if (gpu.Get() != device.Get() || old.Width != desc.Width || old.Height != desc.Height ||
            old.Format != desc.Format) setup(gpu.Get(), desc);

        deferred->CopyResource(image.Get(), src);
        deferred->CSSetShader(shader.Get(), nullptr, 0);
        deferred->CSSetSamplers(0, 1, sampler.GetAddressOf());
        deferred->CSSetShaderResources(0, 1, pixels.GetAddressOf());
        deferred->CSSetUnorderedAccessViews(0, 1, output.GetAddressOf(), nullptr);
        deferred->Dispatch(profile.stride/32, profile.rows/16, 1);
        deferred->CopyResource(staging.Get(), converted.Get());
        ComPtr<ID3D11CommandList> commands;
        check(deferred->FinishCommandList(FALSE, &commands));
        // Restore the capture device's pipeline state after conversion.
        immediate->ExecuteCommandList(commands.Get(), TRUE);
        immediate->Flush();
        D3D11_MAPPED_SUBRESOURCE mapped{};
        auto deadline = std::chrono::steady_clock::now() + 50ms;
        HRESULT hr;
        for (unsigned polls = 1; ; ++polls) {
            hr = immediate->Map(staging.Get(), 0, D3D11_MAP_READ, D3D11_MAP_FLAG_DO_NOT_WAIT, &mapped);
            if (hr != DXGI_ERROR_WAS_STILL_DRAWING) break;
            if (std::chrono::steady_clock::now() >= deadline) return false;
            if (polls % 64 == 0) SwitchToThread();
            else YieldProcessor();
        }
        check(hr);
        vk.update(slot, Data(static_cast<uint8_t*>(mapped.pData), profile.rawSize()));
        immediate->Unmap(staging.Get(), 0);
        return true;
    }
};
}

extern "C" __declspec(dllexport) void* vbc2_open_v3(const wchar_t* shaders, uint32_t w, uint32_t h, uint32_t fps, uint32_t kbps) noexcept {
    try { return shaders ? new Session(shaders, Profile::make(w,h,fps,kbps)) : nullptr; }
    catch (...) { return nullptr; }
}

extern "C" __declspec(dllexport) int vbc2_encode_v3(
    void* state, ID3D11Texture2D* src, int refresh, uint8_t* out, uint32_t capacity) noexcept {
    if (!state || !src || !out || capacity < sizeof(Header)+intraCapacity) return -1;
    try {
        auto& session = *static_cast<Session*>(state);
        // A late readback has not touched the reference, sequence or budget.
        // Keep any IDR request until a fresh picture actually reaches the encoder.
        session.pendingRefresh |= refresh != 0;
        if (!session.upload(src)) {
            if (++session.missed >= 3) throw std::runtime_error("D3D11 readback stalled for three frames");
            return 0;
        }
        session.missed = 0;
        auto frame = session.encoder.encode(session.slot, session.pendingRefresh);
        session.pendingRefresh = false;
        std::memcpy(out, &frame.header, sizeof(Header));
        std::memcpy(out + sizeof(Header), frame.payload.data(), frame.payload.size());
        return int(sizeof(Header) + frame.payload.size());
    } catch (const std::exception& e) {
        if (std::getenv("VBC_CPU_TEST")) std::fprintf(stderr, "VBC2 encode: %s\n", e.what());
        return -1;
    } catch (...) { return -1; }
}

extern "C" __declspec(dllexport) void vbc2_close_v3(void* state) noexcept {
    delete static_cast<Session*>(state);
}
