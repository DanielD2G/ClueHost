/**
 * @file src/platform/windows/audio_devices.cpp
 * @brief Lists the audio output devices the `audio_sink` setting can name.
 */
// platform includes
#include <WinSock2.h>
#include <mmdeviceapi.h>
#include <propidl.h>

// local includes
#include "audio_devices.h"
#include "utf_utils.h"

namespace platf {
  namespace {
    // PKEY_Device_FriendlyName (audio.cpp defines the same key under that name).
    const PROPERTYKEY device_friendly_name_key {
      {0xa45c254e, 0xdf1c, 0x4efd, {0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0}},
      14
    };

    template<typename T>
    struct com_ptr_t {
      T *p = nullptr;

      ~com_ptr_t() {
        if (p) {
          p->Release();
        }
      }
    };
  }  // namespace

  std::vector<audio_device_t> enumerate_audio_sinks() {
    std::vector<audio_device_t> out;

    // S_OK and S_FALSE must be balanced; RPC_E_CHANGED_MODE means COM is already
    // initialized on this thread in another mode, which works for these calls too.
    const HRESULT init = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    const bool uninit = SUCCEEDED(init);
    if (FAILED(init) && init != RPC_E_CHANGED_MODE) {
      return out;
    }

    {
      com_ptr_t<IMMDeviceEnumerator> device_enum;
      com_ptr_t<IMMDeviceCollection> collection;
      if (SUCCEEDED(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, __uuidof(IMMDeviceEnumerator), (void **) &device_enum.p)) &&
          SUCCEEDED(device_enum.p->EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE, &collection.p))) {
        UINT count = 0;
        collection.p->GetCount(&count);
        for (UINT i = 0; i < count; ++i) {
          com_ptr_t<IMMDevice> device;
          if (FAILED(collection.p->Item(i, &device.p))) {
            continue;
          }
          LPWSTR wide_id = nullptr;
          if (FAILED(device.p->GetId(&wide_id)) || !wide_id) {
            continue;
          }
          audio_device_t entry;
          entry.id = utf_utils::to_utf8(wide_id);
          CoTaskMemFree(wide_id);

          com_ptr_t<IPropertyStore> props;
          if (SUCCEEDED(device.p->OpenPropertyStore(STGM_READ, &props.p))) {
            PROPVARIANT name;
            PropVariantInit(&name);
            if (SUCCEEDED(props.p->GetValue(device_friendly_name_key, &name)) && name.vt == VT_LPWSTR && name.pwszVal) {
              entry.name = utf_utils::to_utf8(name.pwszVal);
            }
            PropVariantClear(&name);
          }
          if (entry.name.empty()) {
            entry.name = entry.id;
          }
          out.push_back(std::move(entry));
        }
      }
    }

    if (uninit) {
      CoUninitialize();
    }
    return out;
  }
}  // namespace platf
