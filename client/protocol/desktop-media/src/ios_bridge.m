// Native iOS / iPadOS platform bridge for Nightjar:
// display/ProMotion/EDR/safe-area, orientation, AVAudioSession, CoreHaptics, CoreMotion,
// NWPathMonitor, UIPasteboard (changeCount + PNG), battery/thermal, keyboard inset,
// Apple Pencil interaction, UIActivityViewController share sheet, and QR scanner.
// Compiled with `-fobjc-arc -Wall -Werror -miphoneos-version-min=16.0` (or simulator equivalent).

#import <TargetConditionals.h>
#if TARGET_OS_IPHONE

#import <AVFoundation/AVFoundation.h>
#import <CoreHaptics/CoreHaptics.h>
#import <CoreMotion/CoreMotion.h>
#import <Foundation/Foundation.h>
#import <Network/Network.h>
#import <UIKit/UIKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#include <os/lock.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    uint32_t native_width;
    uint32_t native_height;
    float scale;
    float max_fps;
    float edr_current;
    float edr_potential;
    float safe_top;
    float safe_bottom;
    float safe_left;
    float safe_right;
    bool is_pad;
    bool reduce_motion;
    bool valid;
} NJIosDisplayInfo;

typedef struct {
    bool satisfied;
    bool wifi;
    bool cellular;
    bool wired;
    bool expensive;
    bool constrained;
} NJIosNetworkInfo;

// ---------------------------------------------------------------------------
// Display, ProMotion, EDR, Safe Area, Brightness & Orientation
// ---------------------------------------------------------------------------

static UIScreen *nj_ios_screen_for_window(void *ui_window) {
    if (ui_window) {
        UIWindow *win = (__bridge UIWindow *)ui_window;
        if (win.windowScene && win.windowScene.screen) {
            return win.windowScene.screen;
        }
        if (win.screen) {
            return win.screen;
        }
    }
    for (UIScene *scene in [UIApplication sharedApplication].connectedScenes) {
        if ([scene isKindOfClass:[UIWindowScene class]]) {
            UIWindowScene *ws = (UIWindowScene *)scene;
            if (ws.activationState == UISceneActivationStateForegroundActive && ws.screen) {
                return ws.screen;
            }
        }
    }
    for (UIScene *scene in [UIApplication sharedApplication].connectedScenes) {
        if ([scene isKindOfClass:[UIWindowScene class]]) {
            UIWindowScene *ws = (UIWindowScene *)scene;
            if (ws.screen) {
                return ws.screen;
            }
        }
    }
    return nil;
}

static UIWindow *nj_ios_active_window(void *ui_window) {
    if (ui_window) {
        return (__bridge UIWindow *)ui_window;
    }
    for (UIScene *scene in [UIApplication sharedApplication].connectedScenes) {
        if ([scene isKindOfClass:[UIWindowScene class]]) {
            UIWindowScene *ws = (UIWindowScene *)scene;
            for (UIWindow *w in ws.windows) {
                if (w.isKeyWindow) {
                    return w;
                }
            }
            if (ws.windows.firstObject) {
                return ws.windows.firstObject;
            }
        }
    }
    return nil;
}

bool nj_ios_display_info(void *ui_window, NJIosDisplayInfo *out) {
    if (!out) {
        return false;
    }
    memset(out, 0, sizeof(*out));
    @autoreleasepool {
        UIWindow *win = nj_ios_active_window(ui_window);
        UIScreen *screen = nj_ios_screen_for_window(ui_window);
        if (!screen) {
            return false;
        }
        CGSize nativePx = screen.nativeBounds.size;
        CGSize logical = win ? win.bounds.size : screen.bounds.size;
        // nativeBounds is always portrait on iPhone/iPad; orient it to match current window aspect.
        bool wantLandscape = logical.width > logical.height;
        bool nativeLandscape = nativePx.width > nativePx.height;
        CGFloat nw = wantLandscape != nativeLandscape ? nativePx.height : nativePx.width;
        CGFloat nh = wantLandscape != nativeLandscape ? nativePx.width : nativePx.height;
        out->native_width = (uint32_t)(nw > 0 ? nw : 0);
        out->native_height = (uint32_t)(nh > 0 ? nh : 0);
        out->scale = (float)screen.scale;
        out->max_fps = (float)screen.maximumFramesPerSecond;
        out->edr_current = (float)screen.currentEDRHeadroom;
        out->edr_potential = (float)screen.potentialEDRHeadroom;
        if (win) {
            UIEdgeInsets insets = win.safeAreaInsets;
            out->safe_top = (float)insets.top;
            out->safe_bottom = (float)insets.bottom;
            out->safe_left = (float)insets.left;
            out->safe_right = (float)insets.right;
        }
        out->is_pad = ([UIDevice currentDevice].userInterfaceIdiom == UIUserInterfaceIdiomPad);
        out->reduce_motion = UIAccessibilityIsReduceMotionEnabled() ? true : false;
        out->valid = true;
        return true;
    }
}

bool nj_ios_reduces_motion(void) {
    @autoreleasepool {
        return UIAccessibilityIsReduceMotionEnabled() ? true : false;
    }
}

static bool g_brightness_boosted = false;
static CGFloat g_saved_brightness = -1.0;

void nj_ios_set_hdr_brightness(void *ui_window, bool boost) {
    @autoreleasepool {
        UIScreen *screen = nj_ios_screen_for_window(ui_window);
        if (!screen) {
            return;
        }
        if (boost) {
            if (!g_brightness_boosted) {
                g_saved_brightness = screen.brightness;
                g_brightness_boosted = true;
            }
            screen.brightness = 1.0;
        } else if (g_brightness_boosted) {
            if (g_saved_brightness >= 0.0 && g_saved_brightness <= 1.0) {
                screen.brightness = g_saved_brightness;
            }
            g_brightness_boosted = false;
            g_saved_brightness = -1.0;
        }
    }
}

// mode: 0=Auto, 1=Landscape, 2=Portrait, 3=Rotate(All), 4=ReverseLandscape, 5=LandscapeFlip
void nj_ios_request_orientation(void *ui_window, int32_t mode) {
    @autoreleasepool {
        UIWindow *win = nj_ios_active_window(ui_window);
        UIWindowScene *ws = win.windowScene;
        if (!ws) {
            return;
        }
        UIInterfaceOrientationMask mask = UIInterfaceOrientationMaskAll;
        bool isPad = ([UIDevice currentDevice].userInterfaceIdiom == UIUserInterfaceIdiomPad);
        switch (mode) {
            case 0:
                mask = isPad ? UIInterfaceOrientationMaskAll : UIInterfaceOrientationMaskLandscape;
                break;
            case 1:
                mask = UIInterfaceOrientationMaskLandscapeRight;
                break;
            case 2:
                mask = UIInterfaceOrientationMaskPortrait;
                break;
            case 3:
                mask = UIInterfaceOrientationMaskAll;
                break;
            case 4:
                mask = UIInterfaceOrientationMaskLandscapeLeft;
                break;
            case 5:
                mask = UIInterfaceOrientationMaskLandscape;
                break;
            default:
                mask = UIInterfaceOrientationMaskAll;
                break;
        }
        UIWindowSceneGeometryPreferencesIOS *prefs =
            [[UIWindowSceneGeometryPreferencesIOS alloc] initWithInterfaceOrientations:mask];
        [ws requestGeometryUpdateWithPreferences:prefs errorHandler:^(NSError *error) {
            (void)error;
        }];
    }
}

// ---------------------------------------------------------------------------
// AVAudioSession, Mic Permission, Interruption & Route Change Tracking
// ---------------------------------------------------------------------------

static _Atomic uint64_t g_audio_route_gen = 1;
static _Atomic bool g_audio_interrupted = false;
static bool g_audio_observers_installed = false;

static void nj_ios_install_audio_observers(void) {
    if (g_audio_observers_installed) {
        return;
    }
    g_audio_observers_installed = true;
    NSNotificationCenter *nc = [NSNotificationCenter defaultCenter];
    [nc addObserverForName:AVAudioSessionInterruptionNotification
                    object:nil
                     queue:nil
                usingBlock:^(NSNotification *note) {
        NSNumber *typeNum = note.userInfo[AVAudioSessionInterruptionTypeKey];
        if (!typeNum) return;
        AVAudioSessionInterruptionType type = (AVAudioSessionInterruptionType)typeNum.unsignedIntegerValue;
        if (type == AVAudioSessionInterruptionTypeBegan) {
            atomic_store(&g_audio_interrupted, true);
        } else if (type == AVAudioSessionInterruptionTypeEnded) {
            atomic_store(&g_audio_interrupted, false);
            NSError *err = nil;
            [[AVAudioSession sharedInstance] setActive:YES error:&err];
            atomic_fetch_add(&g_audio_route_gen, 1);
        }
    }];
    [nc addObserverForName:AVAudioSessionRouteChangeNotification
                    object:nil
                     queue:nil
                usingBlock:^(NSNotification *note) {
        (void)note;
        atomic_fetch_add(&g_audio_route_gen, 1);
    }];
}

bool nj_ios_audio_configure(bool with_mic, bool allow_bluetooth) {
    @autoreleasepool {
        nj_ios_install_audio_observers();
        AVAudioSession *session = [AVAudioSession sharedInstance];
        NSError *err = nil;
        AVAudioSessionCategory category = with_mic
            ? AVAudioSessionCategoryPlayAndRecord
            : AVAudioSessionCategoryPlayback;
        AVAudioSessionMode mode = with_mic
            ? AVAudioSessionModeVoiceChat
            : AVAudioSessionModeDefault;
        AVAudioSessionCategoryOptions opts = 0;
        if (with_mic) {
            opts |= AVAudioSessionCategoryOptionDefaultToSpeaker;
            opts |= AVAudioSessionCategoryOptionAllowBluetoothA2DP;
            if (allow_bluetooth) {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
                opts |= AVAudioSessionCategoryOptionAllowBluetooth;
#pragma clang diagnostic pop
            }
        }
        if (![session setCategory:category mode:mode options:opts error:&err]) {
            NSLog(@"Nightjar AVAudioSession setCategory failed: %@", err);
            return false;
        }
        [session setPreferredSampleRate:48000.0 error:nil];
        [session setPreferredIOBufferDuration:0.005 error:nil];
        if (![session setActive:YES error:&err]) {
            NSLog(@"Nightjar AVAudioSession setActive failed: %@", err);
            return false;
        }
        return true;
    }
}

void nj_ios_audio_deactivate(void) {
    @autoreleasepool {
        NSError *err = nil;
        [[AVAudioSession sharedInstance]
            setActive:NO
          withOptions:AVAudioSessionSetActiveOptionNotifyOthersOnDeactivation
                error:&err];
    }
}

uint64_t nj_ios_audio_route_generation(void) {
    return atomic_load(&g_audio_route_gen);
}

bool nj_ios_audio_is_interrupted(void) {
    return atomic_load(&g_audio_interrupted);
}

void nj_ios_request_mic_permission(void) {
    @autoreleasepool {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        [[AVAudioSession sharedInstance] requestRecordPermission:^(BOOL granted) {
            (void)granted;
        }];
#pragma clang diagnostic pop
    }
}

// ---------------------------------------------------------------------------
// CoreHaptics (Device Rumble + Audio-to-Haptics + On-Screen Control Taps)
// ---------------------------------------------------------------------------

static os_unfair_lock g_haptics_lock = OS_UNFAIR_LOCK_INIT;
static CHHapticEngine *g_haptic_engine = nil;
static id<CHHapticAdvancedPatternPlayer> g_rumble_player = nil;
static bool g_rumble_playing = false;

static bool nj_ios_ensure_haptic_engine_locked(void) {
    if (![CHHapticEngine capabilitiesForHardware].supportsHaptics) {
        return false;
    }
    if (!g_haptic_engine) {
        NSError *err = nil;
        CHHapticEngine *engine = [[CHHapticEngine alloc] initAndReturnError:&err];
        if (!engine || err) {
            return false;
        }
        engine.playsHapticsOnly = YES;
        engine.autoShutdownEnabled = YES;
        engine.resetHandler = ^{
            os_unfair_lock_lock(&g_haptics_lock);
            g_rumble_player = nil;
            g_rumble_playing = false;
            if (g_haptic_engine) {
                [g_haptic_engine startAndReturnError:nil];
            }
            os_unfair_lock_unlock(&g_haptics_lock);
        };
        engine.stoppedHandler = ^(CHHapticEngineStoppedReason reason) {
            (void)reason;
            os_unfair_lock_lock(&g_haptics_lock);
            g_rumble_playing = false;
            os_unfair_lock_unlock(&g_haptics_lock);
        };
        if (![engine startAndReturnError:&err]) {
            return false;
        }
        g_haptic_engine = engine;
    }
    if (!g_rumble_player) {
        CHHapticEventParameter *intensity = [[CHHapticEventParameter alloc]
            initWithParameterID:CHHapticEventParameterIDHapticIntensity
                          value:0.0f];
        CHHapticEventParameter *sharpness = [[CHHapticEventParameter alloc]
            initWithParameterID:CHHapticEventParameterIDHapticSharpness
                          value:0.35f];
        CHHapticEvent *event = [[CHHapticEvent alloc]
            initWithEventType:CHHapticEventTypeHapticContinuous
                   parameters:@[intensity, sharpness]
                 relativeTime:0.0
                     duration:30.0];
        NSError *err = nil;
        CHHapticPattern *pattern = [[CHHapticPattern alloc]
            initWithEvents:@[event]
                parameters:@[]
                     error:&err];
        if (!pattern || err) {
            return false;
        }
        id<CHHapticAdvancedPatternPlayer> player =
            [g_haptic_engine createAdvancedPlayerWithPattern:pattern error:&err];
        if (!player || err) {
            return false;
        }
        player.loopEnabled = YES;
        g_rumble_player = player;
    }
    return true;
}

void nj_ios_haptics_set_rumble(float low_freq, float high_freq) {
    @autoreleasepool {
        float lo = low_freq < 0.0f ? 0.0f : (low_freq > 1.0f ? 1.0f : low_freq);
        float hi = high_freq < 0.0f ? 0.0f : (high_freq > 1.0f ? 1.0f : high_freq);
        float combined = lo > hi ? lo : hi;
        float sharpness = (lo + hi > 0.001f) ? (0.15f + 0.75f * (hi / (lo + hi))) : 0.35f;

        os_unfair_lock_lock(&g_haptics_lock);
        if (combined < 0.01f) {
            if (g_rumble_playing && g_rumble_player) {
                [g_rumble_player stopAtTime:CHHapticTimeImmediate error:nil];
                g_rumble_playing = false;
            }
            os_unfair_lock_unlock(&g_haptics_lock);
            return;
        }
        if (!nj_ios_ensure_haptic_engine_locked()) {
            os_unfair_lock_unlock(&g_haptics_lock);
            return;
        }
        [g_haptic_engine startAndReturnError:nil];
        if (!g_rumble_playing) {
            if ([g_rumble_player startAtTime:CHHapticTimeImmediate error:nil]) {
                g_rumble_playing = true;
            }
        }
        if (g_rumble_playing) {
            CHHapticDynamicParameter *pInt = [[CHHapticDynamicParameter alloc]
                initWithParameterID:CHHapticDynamicParameterIDHapticIntensityControl
                              value:combined
                       relativeTime:0.0];
            CHHapticDynamicParameter *pSharp = [[CHHapticDynamicParameter alloc]
                initWithParameterID:CHHapticDynamicParameterIDHapticSharpnessControl
                              value:sharpness
                       relativeTime:0.0];
            [g_rumble_player sendParameters:@[pInt, pSharp] atTime:CHHapticTimeImmediate error:nil];
        }
        os_unfair_lock_unlock(&g_haptics_lock);
    }
}

void nj_ios_haptics_stop(void) {
    @autoreleasepool {
        os_unfair_lock_lock(&g_haptics_lock);
        if (g_rumble_player) {
            [g_rumble_player stopAtTime:CHHapticTimeImmediate error:nil];
            g_rumble_playing = false;
        }
        if (g_haptic_engine) {
            [g_haptic_engine stopWithCompletionHandler:nil];
        }
        os_unfair_lock_unlock(&g_haptics_lock);
    }
}

// style: 0=Light, 1=Medium, 2=Rigid
void nj_ios_haptics_tap(int32_t style) {
    @autoreleasepool {
        dispatch_async(dispatch_get_main_queue(), ^{
            UIImpactFeedbackStyle s = UIImpactFeedbackStyleLight;
            if (style == 1) s = UIImpactFeedbackStyleMedium;
            else if (style == 2) s = UIImpactFeedbackStyleRigid;
            UIImpactFeedbackGenerator *gen = [[UIImpactFeedbackGenerator alloc] initWithStyle:s];
            [gen impactOccurred];
        });
    }
}

// ---------------------------------------------------------------------------
// CoreMotion (Device Gyro / Accel Fallback for Telescopic Controllers)
// ---------------------------------------------------------------------------

static CMMotionManager *g_motion = nil;

void nj_ios_motion_set_enabled(bool enabled) {
    @autoreleasepool {
        if (enabled) {
            if (!g_motion) {
                g_motion = [[CMMotionManager alloc] init];
                g_motion.deviceMotionUpdateInterval = 1.0 / 100.0;
            }
            if (g_motion.isDeviceMotionAvailable && !g_motion.isDeviceMotionActive) {
                [g_motion startDeviceMotionUpdates];
            }
        } else if (g_motion && g_motion.isDeviceMotionActive) {
            [g_motion stopDeviceMotionUpdates];
        }
    }
}

bool nj_ios_motion_read(
    float *gx, float *gy, float *gz,
    float *ax, float *ay, float *az
) {
    @autoreleasepool {
        if (!g_motion || !g_motion.isDeviceMotionActive) {
            return false;
        }
        CMDeviceMotion *m = g_motion.deviceMotion;
        if (!m) {
            return false;
        }
        // Rotation rate in rad/s, acceleration in m/s^2 (matching SDL3 / Moonlight conventions).
        const float G = 9.80665f;
        if (gx) *gx = (float)m.rotationRate.x;
        if (gy) *gy = (float)m.rotationRate.y;
        if (gz) *gz = (float)m.rotationRate.z;
        if (ax) *ax = (float)((m.gravity.x + m.userAcceleration.x) * G);
        if (ay) *ay = (float)((m.gravity.y + m.userAcceleration.y) * G);
        if (az) *az = (float)((m.gravity.z + m.userAcceleration.z) * G);
        return true;
    }
}

// ---------------------------------------------------------------------------
// NWPathMonitor (Live Wi-Fi / Cellular / Wired / Metered Network State)
// ---------------------------------------------------------------------------

static os_unfair_lock g_net_lock = OS_UNFAIR_LOCK_INIT;
static NJIosNetworkInfo g_net_info = {0};
static nw_path_monitor_t g_net_monitor = nil;

void nj_ios_network_start(void) {
    os_unfair_lock_lock(&g_net_lock);
    if (g_net_monitor) {
        os_unfair_lock_unlock(&g_net_lock);
        return;
    }
    nw_path_monitor_t monitor = nw_path_monitor_create();
    g_net_monitor = monitor;
    os_unfair_lock_unlock(&g_net_lock);

    dispatch_queue_t q = dispatch_queue_create("io.github.ramazankara.nightjar.net", DISPATCH_QUEUE_SERIAL);
    nw_path_monitor_set_update_handler(monitor, ^(nw_path_t path) {
        NJIosNetworkInfo info = {0};
        info.satisfied = (nw_path_get_status(path) == nw_path_status_satisfied);
        info.wifi = nw_path_uses_interface_type(path, nw_interface_type_wifi);
        info.cellular = nw_path_uses_interface_type(path, nw_interface_type_cellular);
        info.wired = nw_path_uses_interface_type(path, nw_interface_type_wired);
        info.expensive = nw_path_is_expensive(path);
        info.constrained = nw_path_is_constrained(path);
        os_unfair_lock_lock(&g_net_lock);
        g_net_info = info;
        os_unfair_lock_unlock(&g_net_lock);
    });
    nw_path_monitor_set_queue(monitor, q);
    nw_path_monitor_start(monitor);
}

bool nj_ios_network_read(NJIosNetworkInfo *out) {
    if (!out) {
        return false;
    }
    nj_ios_network_start();
    os_unfair_lock_lock(&g_net_lock);
    *out = g_net_info;
    os_unfair_lock_unlock(&g_net_lock);
    return out->satisfied;
}

// ---------------------------------------------------------------------------
// UIPasteboard (changeCount guard against iOS 16+ paste banners + PNG support)
// ---------------------------------------------------------------------------

int64_t nj_ios_pasteboard_change_count(void) {
    @autoreleasepool {
        return (int64_t)[UIPasteboard generalPasteboard].changeCount;
    }
}

bool nj_ios_pasteboard_has_strings(void) {
    @autoreleasepool {
        return [UIPasteboard generalPasteboard].hasStrings ? true : false;
    }
}

bool nj_ios_pasteboard_has_image(void) {
    @autoreleasepool {
        return [UIPasteboard generalPasteboard].hasImages ? true : false;
    }
}

bool nj_ios_pasteboard_read_png(uint8_t **out_data, size_t *out_len) {
    if (!out_data || !out_len) {
        return false;
    }
    *out_data = NULL;
    *out_len = 0;
    @autoreleasepool {
        UIPasteboard *pb = [UIPasteboard generalPasteboard];
        if (!pb.hasImages) {
            return false;
        }
        UIImage *img = pb.image;
        if (!img) {
            return false;
        }
        NSData *png = UIImagePNGRepresentation(img);
        if (!png || png.length == 0) {
            return false;
        }
        uint8_t *copy = (uint8_t *)malloc(png.length);
        if (!copy) {
            return false;
        }
        memcpy(copy, png.bytes, png.length);
        *out_data = copy;
        *out_len = png.length;
        return true;
    }
}

void nj_ios_free_buffer(uint8_t *ptr) {
    free(ptr);
}

bool nj_ios_pasteboard_write_png(const uint8_t *data, size_t len) {
    if (!data || len == 0) {
        return false;
    }
    @autoreleasepool {
        NSData *nsData = [NSData dataWithBytes:data length:len];
        UIImage *img = [UIImage imageWithData:nsData];
        if (!img) {
            return false;
        }
        [UIPasteboard generalPasteboard].image = img;
        return true;
    }
}

// ---------------------------------------------------------------------------
// Battery, Thermal State, Keyboard Occlusion Height & Share Sheet
// ---------------------------------------------------------------------------

int32_t nj_ios_battery_percent(void) {
    @autoreleasepool {
        UIDevice *dev = [UIDevice currentDevice];
        if (!dev.batteryMonitoringEnabled) {
            dev.batteryMonitoringEnabled = YES;
        }
        float level = dev.batteryLevel;
        if (level < 0.0f) {
            return -1;
        }
        int pct = (int)(level * 100.0f + 0.5f);
        return pct > 100 ? 100 : pct;
    }
}

int32_t nj_ios_thermal_state(void) {
    @autoreleasepool {
        return (int32_t)[NSProcessInfo processInfo].thermalState;
    }
}

static _Atomic uint32_t g_keyboard_height_bits = 0;
static bool g_keyboard_observer_installed = false;

static void nj_ios_store_float(_Atomic uint32_t *slot, float v) {
    uint32_t bits = 0;
    memcpy(&bits, &v, sizeof(bits));
    atomic_store(slot, bits);
}

static float nj_ios_load_float(_Atomic uint32_t *slot) {
    uint32_t bits = atomic_load(slot);
    float v = 0.0f;
    memcpy(&v, &bits, sizeof(v));
    return v;
}

void nj_ios_install_keyboard_observer(void) {
    if (g_keyboard_observer_installed) {
        return;
    }
    g_keyboard_observer_installed = true;
    NSNotificationCenter *nc = [NSNotificationCenter defaultCenter];
    [nc addObserverForName:UIKeyboardWillChangeFrameNotification
                    object:nil
                     queue:[NSOperationQueue mainQueue]
                usingBlock:^(NSNotification *note) {
        NSValue *val = note.userInfo[UIKeyboardFrameEndUserInfoKey];
        if (!val) return;
        CGRect endFrame = val.CGRectValue;
        UIWindow *win = nj_ios_active_window(NULL);
        if (!win) return;
        CGRect local = [win convertRect:endFrame fromWindow:nil];
        CGFloat overlap = win.bounds.size.height - local.origin.y;
        nj_ios_store_float(&g_keyboard_height_bits, overlap > 0.0 ? (float)overlap : 0.0f);
    }];
    [nc addObserverForName:UIKeyboardWillHideNotification
                    object:nil
                     queue:[NSOperationQueue mainQueue]
                usingBlock:^(NSNotification *note) {
        (void)note;
        nj_ios_store_float(&g_keyboard_height_bits, 0.0f);
    }];
}

float nj_ios_keyboard_height(void) {
    nj_ios_install_keyboard_observer();
    return nj_ios_load_float(&g_keyboard_height_bits);
}

bool nj_ios_share_file(void *ui_window, const char *path) {
    if (!path || path[0] == '\0') {
        return false;
    }
    NSString *nsPath = [NSString stringWithUTF8String:path];
    if (!nsPath) {
        return false;
    }
    NSURL *url = [NSURL fileURLWithPath:nsPath];
    dispatch_async(dispatch_get_main_queue(), ^{
        @autoreleasepool {
            UIWindow *win = nj_ios_active_window(ui_window);
            UIViewController *vc = win.rootViewController;
            while (vc.presentedViewController) {
                vc = vc.presentedViewController;
            }
            if (!vc) {
                return;
            }
            UIActivityViewController *activity =
                [[UIActivityViewController alloc] initWithActivityItems:@[url] applicationActivities:nil];
            if (activity.popoverPresentationController) {
                activity.popoverPresentationController.sourceView = vc.view;
                activity.popoverPresentationController.sourceRect =
                    CGRectMake(vc.view.bounds.size.width * 0.5, vc.view.bounds.size.height * 0.5, 1, 1);
            }
            [vc presentViewController:activity animated:YES completion:nil];
        }
    });
    return true;
}

// ---------------------------------------------------------------------------
// Apple Pencil Double-Tap Interaction
// ---------------------------------------------------------------------------

static _Atomic uint32_t g_pencil_taps = 0;

@interface NJPencilHandler : NSObject <UIPencilInteractionDelegate>
@end

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-implementations"
@implementation NJPencilHandler
- (void)pencilInteractionDidTap:(UIPencilInteraction *)interaction {
    (void)interaction;
    atomic_fetch_add(&g_pencil_taps, 1);
}
@end
#pragma clang diagnostic pop

static NJPencilHandler *g_pencil_handler = nil;
static UIPencilInteraction *g_pencil_interaction = nil;

void nj_ios_install_pencil_interaction(void *ui_window) {
    @autoreleasepool {
        if (g_pencil_interaction) {
            return;
        }
        UIWindow *win = nj_ios_active_window(ui_window);
        UIView *view = win.rootViewController.view;
        if (!view) {
            return;
        }
        g_pencil_handler = [NJPencilHandler new];
        UIPencilInteraction *interaction = [[UIPencilInteraction alloc] init];
        interaction.delegate = g_pencil_handler;
        [view addInteraction:interaction];
        g_pencil_interaction = interaction;
    }
}

uint32_t nj_ios_take_pencil_taps(void) {
    return atomic_exchange(&g_pencil_taps, 0);
}

// ---------------------------------------------------------------------------
// Camera QR Code Scanner for rubylight://pair and rubylight://invite
// ---------------------------------------------------------------------------

static os_unfair_lock g_qr_lock = OS_UNFAIR_LOCK_INIT;
static char *g_qr_result = NULL;

@interface NJQrScannerVC : UIViewController <AVCaptureMetadataOutputObjectsDelegate>
@property (nonatomic, strong) AVCaptureSession *session;
@property (nonatomic, strong) AVCaptureVideoPreviewLayer *preview;
@end

@implementation NJQrScannerVC

- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = [UIColor blackColor];

#if !TARGET_OS_SIMULATOR
    AVCaptureDevice *device = [AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeVideo];
    NSError *err = nil;
    AVCaptureDeviceInput *input = device ? [AVCaptureDeviceInput deviceInputWithDevice:device error:&err] : nil;
    if (input) {
        self.session = [[AVCaptureSession alloc] init];
        if ([self.session canAddInput:input]) {
            [self.session addInput:input];
        }
        AVCaptureMetadataOutput *output = [[AVCaptureMetadataOutput alloc] init];
        if ([self.session canAddOutput:output]) {
            [self.session addOutput:output];
            [output setMetadataObjectsDelegate:self queue:dispatch_get_main_queue()];
            output.metadataObjectTypes = @[AVMetadataObjectTypeQRCode];
        }
        self.preview = [AVCaptureVideoPreviewLayer layerWithSession:self.session];
        self.preview.videoGravity = AVLayerVideoGravityResizeAspectFill;
        self.preview.frame = self.view.bounds;
        [self.view.layer addSublayer:self.preview];
        AVCaptureSession *sess = self.session;
        dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
            [sess startRunning];
        });
    }
#endif

    UIButton *cancel = [UIButton buttonWithType:UIButtonTypeSystem];
    [cancel setTitle:@"Cancel" forState:UIControlStateNormal];
    cancel.titleLabel.font = [UIFont boldSystemFontOfSize:17.0];
    [cancel setTitleColor:[UIColor whiteColor] forState:UIControlStateNormal];
    cancel.backgroundColor = [UIColor colorWithWhite:0.1 alpha:0.75];
    cancel.layer.cornerRadius = 12.0;
    cancel.translatesAutoresizingMaskIntoConstraints = NO;
    [cancel addTarget:self action:@selector(onCancel) forControlEvents:UIControlEventTouchUpInside];
    [self.view addSubview:cancel];
    [NSLayoutConstraint activateConstraints:@[
        [cancel.topAnchor constraintEqualToAnchor:self.view.safeAreaLayoutGuide.topAnchor constant:16.0],
        [cancel.trailingAnchor constraintEqualToAnchor:self.view.safeAreaLayoutGuide.trailingAnchor constant:-16.0],
        [cancel.widthAnchor constraintGreaterThanOrEqualToConstant:88.0],
        [cancel.heightAnchor constraintEqualToConstant:44.0],
    ]];
}

- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    self.preview.frame = self.view.bounds;
}

- (void)onCancel {
    if (self.session.isRunning) {
        [self.session stopRunning];
    }
    [self dismissViewControllerAnimated:YES completion:nil];
}

- (void)captureOutput:(AVCaptureOutput *)output
didOutputMetadataObjects:(NSArray<__kindof AVMetadataObject *> *)metadataObjects
       fromConnection:(AVCaptureConnection *)connection {
    (void)output;
    (void)connection;
    for (AVMetadataObject *obj in metadataObjects) {
        if ([obj isKindOfClass:[AVMetadataMachineReadableCodeObject class]]) {
            NSString *val = ((AVMetadataMachineReadableCodeObject *)obj).stringValue;
            if (val.length > 0) {
                const char *utf8 = val.UTF8String;
                if (utf8) {
                    os_unfair_lock_lock(&g_qr_lock);
                    free(g_qr_result);
                    g_qr_result = strdup(utf8);
                    os_unfair_lock_unlock(&g_qr_lock);
                }
                [self onCancel];
                return;
            }
        }
    }
}

@end

bool nj_ios_qr_scan_start(void *ui_window) {
#if TARGET_OS_SIMULATOR
    (void)ui_window;
    return false;
#else
    dispatch_async(dispatch_get_main_queue(), ^{
        @autoreleasepool {
            UIWindow *win = nj_ios_active_window(ui_window);
            UIViewController *vc = win.rootViewController;
            while (vc.presentedViewController) {
                vc = vc.presentedViewController;
            }
            if (!vc) {
                return;
            }
            NJQrScannerVC *scanner = [NJQrScannerVC new];
            scanner.modalPresentationStyle = UIModalPresentationFullScreen;
            [vc presentViewController:scanner animated:YES completion:nil];
        }
    });
    return true;
#endif
}

size_t nj_ios_qr_scan_take(char *buf, size_t cap) {
    if (!buf || cap == 0) {
        return 0;
    }
    os_unfair_lock_lock(&g_qr_lock);
    char *res = g_qr_result;
    g_qr_result = NULL;
    os_unfair_lock_unlock(&g_qr_lock);
    if (!res) {
        return 0;
    }
    size_t len = strlen(res);
    size_t copy = len < (cap - 1) ? len : (cap - 1);
    memcpy(buf, res, copy);
    buf[copy] = '\0';
    free(res);
    return copy;
}

#endif // TARGET_OS_IPHONE
