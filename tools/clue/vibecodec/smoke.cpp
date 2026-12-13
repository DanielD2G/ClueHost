#include "src/vibecodec.h"
#include <wrl/client.h>
#include <iostream>
#include "stream.hpp"

int main(int argc,char**) try {
    using Microsoft::WRL::ComPtr;
    using namespace vbc2;
    vibecodec::adapter api;
    const bool software=argc>1;
    auto p=software?Profile::make(638,358,60,20000):Profile::make(3040,1904,165,300000);
    if (!api.start(p.width,p.height,p.fps,p.kbps)) throw std::runtime_error("VBC2 adapter failed to initialize");
    if (!vibecodec::profile(2,3040,1904,165,0,0,300000) ||
        vibecodec::profile(1,3040,1904,165,0,0,300000) ||
        vibecodec::profile(2,3040,1904,165,1,0,300000) ||
        !vibecodec::profile(2,3040,1904,165,0,0,150000) ||
        !vibecodec::profile(2,1920,1080,60,0,0,50000) ||
        vibecodec::profile(2,3040,1904,165,0,0,20000))
        throw std::runtime_error("Profile gate");
    ComPtr<ID3D11Device> gpu;
    ComPtr<ID3D11DeviceContext> ctx;
    if (FAILED(D3D11CreateDevice(nullptr, software?D3D_DRIVER_TYPE_WARP:D3D_DRIVER_TYPE_HARDWARE, nullptr, 0, nullptr, 0,
                                 D3D11_SDK_VERSION, &gpu, nullptr, &ctx))) return 2;
    D3D11_TEXTURE2D_DESC d{};
    d.Width=p.width; d.Height=p.height;
    d.ArraySize=d.SampleDesc.Count=d.MipLevels=1;
    d.Format=DXGI_FORMAT_B8G8R8A8_UNORM;
    d.BindFlags=D3D11_BIND_RENDER_TARGET;
    ComPtr<ID3D11Texture2D> image;
    ComPtr<ID3D11RenderTargetView> view;
    if (FAILED(gpu->CreateTexture2D(&d,nullptr,&image)) ||
        FAILED(gpu->CreateRenderTargetView(image.Get(),nullptr,&view))) return 3;
    Engine vk(p);
    vk.open(vibecodec::directory()/"shaders");
    StreamDecoder decoder(vk);
    std::vector<uint8_t> buf, nv12(p.rawSize());
    unsigned skipped = 0;
    for (unsigned i=0; i<165; ++i) {
        float grey = i < 80 || i >= 130 ? 0.f : 1.f;
        float rgba[] = {grey,grey,grey,1.f};
        ctx->ClearRenderTargetView(view.Get(),rgba);
        bool key=false;
        bool refresh = i==80;
        do {
            if (!api.frame(image.Get(),refresh,buf,key))
                throw std::runtime_error("Capture failed on frame " + std::to_string(i));
            refresh = false; // A skipped refresh must survive even without a second request.
            if (buf.empty() && ++skipped > 10) throw std::runtime_error("Excessive readback stalls");
        } while (buf.empty());
        if ((!i||i==80||i==130)&&!key)
            throw std::runtime_error("Recovery failed on frame " + std::to_string(i));
        Header h;
        std::memcpy(&h,buf.data(),sizeof h);
        if (h.index != i) throw std::runtime_error("Sequence gap");
        decoder.receive({h,Data(buf).subspan(sizeof h)});
        if (!i || i==80 || i==130 || i==164) {
            vk.download(nv12);
            if (std::abs(int(nv12[0])-(grey==0.f?16:235))>2 || std::abs(int(nv12[p.area()])-128)>2)
                throw std::runtime_error("NV12 mismatch");
        }
    }
    std::cout << "VBC2: 165 D3D11 frames passed including forced refresh and NV12 checks, skipped=" << skipped << "\n";
} catch(const std::exception& e) { std::cerr << e.what() << "\n"; return 1; }
