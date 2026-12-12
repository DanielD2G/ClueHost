#include "src/vibecodec.h"
#include <wrl/client.h>
#include <iostream>
#include "codec.hpp"

int main() try {
    using Microsoft::WRL::ComPtr;
    using namespace vbc2;
    vibecodec::adapter api;
    if (!api.start()) throw std::runtime_error("VBC2 adapter failed to initialize");
    if (!vibecodec::profile(2,3040,1904,165,0,0,300000) ||
        vibecodec::profile(1,3040,1904,165,0,0,300000) ||
        vibecodec::profile(2,3040,1904,165,1,0,300000) ||
        vibecodec::profile(2,3040,1904,165,0,0,150000))
        throw std::runtime_error("Profile gate");
    ComPtr<ID3D11Device> gpu;
    ComPtr<ID3D11DeviceContext> ctx;
    if (FAILED(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, 0, nullptr, 0,
                                 D3D11_SDK_VERSION, &gpu, nullptr, &ctx))) return 2;
    D3D11_TEXTURE2D_DESC d{};
    d.Width=width; d.Height=height;
    d.ArraySize=d.SampleDesc.Count=d.MipLevels=1;
    d.Format=DXGI_FORMAT_B8G8R8A8_UNORM;
    d.BindFlags=D3D11_BIND_RENDER_TARGET;
    ComPtr<ID3D11Texture2D> image;
    ComPtr<ID3D11RenderTargetView> view;
    if (FAILED(gpu->CreateTexture2D(&d,nullptr,&image)) ||
        FAILED(gpu->CreateRenderTargetView(image.Get(),nullptr,&view))) return 3;
    Engine vk;
    vk.open(vibecodec::directory()/"shaders");
    Decoder decoder(vk);
    std::vector<uint8_t> buf, nv12(rawSize);
    for (unsigned i=0; i<165; ++i) {
        float grey = i < 80 ? 0.f : 1.f;
        float rgba[] = {grey,grey,grey,1.f};
        ctx->ClearRenderTargetView(view.Get(),rgba);
        bool key=false;
        if (!api.frame(image.Get(),i==80,buf,key) || ((!i||i==80)&&!key))
            throw std::runtime_error("Capture or recovery failed");
        Header h;
        std::memcpy(&h,buf.data(),sizeof h);
        decoder.receive({h,Data(buf).subspan(sizeof h)});
        if (!i || i==80 || i==164) {
            vk.download(nv12);
            if (std::abs(int(nv12[0])-(i<80?16:235))>2 || std::abs(int(nv12[area])-128)>2)
                throw std::runtime_error("NV12 mismatch");
        }
    }
    std::cout << "VBC2: 165 D3D11 frames passed including forced refresh and NV12 checks\n";
} catch(const std::exception& e) { std::cerr << e.what() << "\n"; return 1; }
