// macOS dual-path video presenter (`AVSampleBufferDisplayLayer` direct display plane +
// `CVMetalTextureCache` -> `CAMetalLayer` zero-copy single-pass render) and `CADisplayLink`
// latch timing for phase lock (#116).
// Compiled with `-fobjc-arc -Wall -Werror -mmacosx-version-min=13.0`.

#import <AppKit/AppKit.h>
#import <AVFoundation/AVFoundation.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import <Foundation/Foundation.h>
#import <Metal/Metal.h>
#import <QuartzCore/QuartzCore.h>
#include <os/lock.h>
#include <stdbool.h>
#include <stdint.h>

typedef struct {
    double timestamp_secs;
    double target_timestamp_secs;
    double duration_secs;
    bool valid;
} NJDisplayLatch;

// Avoid `@available(macOS 14.0, *)`: Rust links the final binary without Clang's
// `libclang_rt.osx.a`, leaving Clang's `___isPlatformVersionAtLeast` symbol undefined
// when targeting `-mmacosx-version-min=13.0`.
static bool nj_macos_14_or_newer(void) {
    NSOperatingSystemVersion version = { 14, 0, 0 };
    return [[NSProcessInfo processInfo] isOperatingSystemAtLeastVersion:version];
}

// --- Direct Display Plane (AVSampleBufferDisplayLayer) ---

@interface NJDirectPlane : NSObject
@property (nonatomic, strong) AVSampleBufferDisplayLayer *layer;
@end

@implementation NJDirectPlane
- (void)dealloc {
    AVSampleBufferDisplayLayer *layer = _layer;
    if (layer) {
        [layer removeFromSuperlayer];
    }
}
@end

void *nj_direct_plane_new(void *cocoa_window) {
    @autoreleasepool {
        if (!cocoa_window) {
            return NULL;
        }
        NSWindow *window = (__bridge NSWindow *)cocoa_window;
        NSView *view = window.contentView;
        if (!view) {
            return NULL;
        }
        view.wantsLayer = YES;
        CALayer *root = view.layer;
        if (!root) {
            return NULL;
        }
        AVSampleBufferDisplayLayer *layer = [AVSampleBufferDisplayLayer layer];
        layer.videoGravity = AVLayerVideoGravityResizeAspect;
        layer.frame = root.bounds;
        layer.autoresizingMask = kCALayerWidthSizable | kCALayerHeightSizable;
        layer.hidden = YES;
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        [root addSublayer:layer];
        [CATransaction commit];

        NJDirectPlane *plane = [NJDirectPlane new];
        plane.layer = layer;
        return (__bridge_retained void *)plane;
    }
}

bool nj_direct_plane_enqueue(void *plane_ptr, void *pixel_buffer, uint64_t pts_us) {
    @autoreleasepool {
        if (!plane_ptr || !pixel_buffer) {
            return false;
        }
        NJDirectPlane *plane = (__bridge NJDirectPlane *)plane_ptr;
        AVSampleBufferDisplayLayer *layer = plane.layer;
        if (!layer) {
            return false;
        }
        CVPixelBufferRef buffer = (CVPixelBufferRef)pixel_buffer;
        CMVideoFormatDescriptionRef formatDesc = NULL;
        OSStatus status = CMVideoFormatDescriptionCreateForImageBuffer(
            kCFAllocatorDefault,
            buffer,
            &formatDesc
        );
        if (status != noErr || !formatDesc) {
            return false;
        }
        CMSampleTimingInfo timing;
        timing.duration = kCMTimeInvalid;
        timing.presentationTimeStamp = CMTimeMake((int64_t)pts_us, 1000000);
        timing.decodeTimeStamp = kCMTimeInvalid;
        CMSampleBufferRef sample = NULL;
        status = CMSampleBufferCreateReadyWithImageBuffer(
            kCFAllocatorDefault,
            buffer,
            formatDesc,
            &timing,
            &sample
        );
        CFRelease(formatDesc);
        if (status != noErr || !sample) {
            return false;
        }
        CFArrayRef attachments = CMSampleBufferGetSampleAttachmentsArray(sample, true);
        if (attachments && CFArrayGetCount(attachments) > 0) {
            CFMutableDictionaryRef dict = (CFMutableDictionaryRef)CFArrayGetValueAtIndex(attachments, 0);
            CFDictionarySetValue(dict, kCMSampleAttachmentKey_DisplayImmediately, kCFBooleanTrue);
        }

        bool ok = false;
        if (nj_macos_14_or_newer() && [layer respondsToSelector:@selector(sampleBufferRenderer)]) {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunguarded-availability-new"
            AVSampleBufferVideoRenderer *renderer = layer.sampleBufferRenderer;
            if (renderer.status == AVQueuedSampleBufferRenderingStatusFailed) {
                [renderer flush];
            }
            if (renderer.status != AVQueuedSampleBufferRenderingStatusFailed) {
                [renderer enqueueSampleBuffer:sample];
                ok = renderer.status != AVQueuedSampleBufferRenderingStatusFailed;
            }
#pragma clang diagnostic pop
        } else {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
            if (layer.status == AVQueuedSampleBufferRenderingStatusFailed) {
                [layer flush];
            }
            if (layer.status != AVQueuedSampleBufferRenderingStatusFailed) {
                [layer enqueueSampleBuffer:sample];
                ok = layer.status != AVQueuedSampleBufferRenderingStatusFailed;
            }
#pragma clang diagnostic pop
        }
        CFRelease(sample);
        return ok;
    }
}

void nj_direct_plane_set_visible(void *plane_ptr, bool visible, bool flush) {
    @autoreleasepool {
        if (!plane_ptr) {
            return;
        }
        NJDirectPlane *plane = (__bridge NJDirectPlane *)plane_ptr;
        AVSampleBufferDisplayLayer *layer = plane.layer;
        if (!layer) {
            return;
        }
        if (flush) {
            if (nj_macos_14_or_newer() && [layer respondsToSelector:@selector(sampleBufferRenderer)]) {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunguarded-availability-new"
                [layer.sampleBufferRenderer flush];
#pragma clang diagnostic pop
            } else {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
                [layer flush];
#pragma clang diagnostic pop
            }
        }
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        if (layer.superlayer) {
            layer.frame = layer.superlayer.bounds;
        }
        layer.hidden = !visible;
        [CATransaction commit];
    }
}

void nj_direct_plane_free(void *plane_ptr) {
    @autoreleasepool {
        if (!plane_ptr) {
            return;
        }
        NJDirectPlane *plane = (__bridge NJDirectPlane *)plane_ptr;
        if (plane.layer) {
            [CATransaction begin];
            [CATransaction setDisableActions:YES];
            plane.layer.hidden = YES;
            [plane.layer removeFromSuperlayer];
            [CATransaction commit];
            plane.layer = nil;
        }
        (void)CFBridgingRelease(plane_ptr);
    }
}

// --- Metal Zero-Copy Single-Pass Presenter (CVMetalTextureCache -> CAMetalLayer) ---

@interface NJMetalPresenter : NSObject {
@public
    CVMetalTextureCacheRef cache;
    unsigned int frames;
}
@property (nonatomic, strong) CAMetalLayer *layer;
@property (nonatomic, strong) id<MTLDevice> device;
@property (nonatomic, strong) id<MTLCommandQueue> queue;
@property (nonatomic, strong) id<MTLRenderPipelineState> pipeline;
@end

@implementation NJMetalPresenter
- (void)dealloc {
    if (cache) {
        CFRelease(cache);
        cache = NULL;
    }
}
@end

static id<MTLRenderPipelineState> nj_metal_present_pipeline(id<MTLDevice> device, MTLPixelFormat format) {
    NSString *source = @"#include <metal_stdlib>\nusing namespace metal;\n"
    "struct VOut { float4 pos [[position]]; float2 uv; };\n"
    "vertex VOut nj_vs(uint vid [[vertex_id]]) {\n"
    "    float2 p = float2((vid << 1) & 2, vid & 2);\n"
    "    VOut o;\n"
    "    o.pos = float4(p * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);\n"
    "    o.uv = p;\n"
    "    return o;\n"
    "}\n"
    "fragment float4 nj_fs(VOut in [[stage_in]],\n"
    "    texture2d<float, access::sample> yTex [[texture(0)]],\n"
    "    texture2d<float, access::sample> uvTex [[texture(1)]],\n"
    "    constant float4 *p [[buffer(0)]]) {\n"
    "    constexpr sampler sm(coord::normalized, address::clamp_to_edge, filter::linear);\n"
    "    float l = (yTex.sample(sm, in.uv).r - p[0].x) * p[0].y;\n"
    "    float2 c = (uvTex.sample(sm, in.uv).rg - p[0].z) * p[0].w;\n"
    "    float3 rgb = clamp(float3(l + p[1].x * c.y, l + p[1].y * c.x + p[1].z * c.y, l + p[1].w * c.x), 0.0, 1.0);\n"
    "    return float4(rgb, 1.0);\n"
    "}\n";
    NSError *error = nil;
    id<MTLLibrary> lib = [device newLibraryWithSource:source options:nil error:&error];
    if (!lib) {
        NSLog(@"Nightjar Metal presenter shader error: %@", error);
        return nil;
    }
    MTLRenderPipelineDescriptor *desc = [MTLRenderPipelineDescriptor new];
    desc.vertexFunction = [lib newFunctionWithName:@"nj_vs"];
    desc.fragmentFunction = [lib newFunctionWithName:@"nj_fs"];
    desc.colorAttachments[0].pixelFormat = format;
    id<MTLRenderPipelineState> state = [device newRenderPipelineStateWithDescriptor:desc error:&error];
    if (!state) {
        NSLog(@"Nightjar Metal presenter pipeline error: %@", error);
    }
    return state;
}

void *nj_metal_present_new(void *metal_layer, void *shared_queue) {
    @autoreleasepool {
        if (!metal_layer) {
            return NULL;
        }
        CAMetalLayer *layer = (__bridge CAMetalLayer *)metal_layer;
        id<MTLDevice> device = layer.device;
        if (!device) {
            return NULL;
        }
        layer.presentsWithTransaction = NO;
        id<MTLCommandQueue> queue = shared_queue
            ? (__bridge id<MTLCommandQueue>)shared_queue
            : [device newCommandQueue];
        if (!queue) {
            return NULL;
        }
        id<MTLRenderPipelineState> pipeline = nj_metal_present_pipeline(device, layer.pixelFormat);
        if (!pipeline) {
            return NULL;
        }
        CVMetalTextureCacheRef cache = NULL;
        if (CVMetalTextureCacheCreate(kCFAllocatorDefault, NULL, device, NULL, &cache) != kCVReturnSuccess || !cache) {
            return NULL;
        }
        NJMetalPresenter *p = [NJMetalPresenter new];
        p.layer = layer;
        p.device = device;
        p.queue = queue;
        p.pipeline = pipeline;
        p->cache = cache;
        p->frames = 0;
        return (__bridge_retained void *)p;
    }
}

void nj_metal_present_set_vsync(void *presenter_ptr, bool display_sync) {
    @autoreleasepool {
        if (!presenter_ptr) {
            return;
        }
        NJMetalPresenter *p = (__bridge NJMetalPresenter *)presenter_ptr;
        p.layer.displaySyncEnabled = display_sync;
    }
}

bool nj_metal_present_frame(
    void *presenter_ptr,
    void *pixel_buffer,
    const float *yuv_params,
    double target_time_secs
) {
    @autoreleasepool {
        if (!presenter_ptr || !pixel_buffer || !yuv_params) {
            return false;
        }
        NJMetalPresenter *p = (__bridge NJMetalPresenter *)presenter_ptr;
        CVPixelBufferRef buffer = (CVPixelBufferRef)pixel_buffer;
        if (CVPixelBufferGetPlaneCount(buffer) < 2) {
            return false;
        }
        OSType fmt = CVPixelBufferGetPixelFormatType(buffer);
        bool ten = fmt == kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange
            || fmt == kCVPixelFormatType_420YpCbCr10BiPlanarFullRange
            || fmt == kCVPixelFormatType_444YpCbCr10BiPlanarVideoRange
            || fmt == kCVPixelFormatType_444YpCbCr10BiPlanarFullRange;

        CVMetalTextureRef planes[2] = { NULL, NULL };
        for (size_t i = 0; i < 2; i++) {
            MTLPixelFormat mf = i == 0
                ? (ten ? MTLPixelFormatR16Unorm : MTLPixelFormatR8Unorm)
                : (ten ? MTLPixelFormatRG16Unorm : MTLPixelFormatRG8Unorm);
            if (CVMetalTextureCacheCreateTextureFromImage(
                    kCFAllocatorDefault,
                    p->cache,
                    buffer,
                    NULL,
                    mf,
                    CVPixelBufferGetWidthOfPlane(buffer, i),
                    CVPixelBufferGetHeightOfPlane(buffer, i),
                    i,
                    &planes[i]) != kCVReturnSuccess) {
                for (size_t j = 0; j < 2; j++) {
                    if (planes[j]) CFRelease(planes[j]);
                }
                return false;
            }
        }

        id<CAMetalDrawable> drawable = [p.layer nextDrawable];
        if (!drawable) {
            CFRelease(planes[0]);
            CFRelease(planes[1]);
            return false;
        }
        id<MTLCommandBuffer> command = [p.queue commandBuffer];
        if (!command) {
            CFRelease(planes[0]);
            CFRelease(planes[1]);
            return false;
        }
        MTLRenderPassDescriptor *rp = [MTLRenderPassDescriptor renderPassDescriptor];
        rp.colorAttachments[0].texture = drawable.texture;
        rp.colorAttachments[0].loadAction = MTLLoadActionDontCare;
        rp.colorAttachments[0].storeAction = MTLStoreActionStore;

        id<MTLRenderCommandEncoder> enc = [command renderCommandEncoderWithDescriptor:rp];
        [enc setRenderPipelineState:p.pipeline];
        [enc setFragmentTexture:CVMetalTextureGetTexture(planes[0]) atIndex:0];
        [enc setFragmentTexture:CVMetalTextureGetTexture(planes[1]) atIndex:1];
        [enc setFragmentBytes:yuv_params length:8 * sizeof(float) atIndex:0];
        [enc drawPrimitives:MTLPrimitiveTypeTriangle vertexStart:0 vertexCount:3];
        [enc endEncoding];

        CFRetain(buffer);
        CVMetalTextureRef p0 = planes[0];
        CVMetalTextureRef p1 = planes[1];
        [command addCompletedHandler:^(id<MTLCommandBuffer> cb) {
            (void)cb;
            CFRelease(p0);
            CFRelease(p1);
            CFRelease(buffer);
        }];

        if (target_time_secs > 0.0) {
            [command presentDrawable:drawable atTime:target_time_secs];
        } else {
            [command presentDrawable:drawable];
        }
        [command commit];

        if (++p->frames >= 60) {
            p->frames = 0;
            CVMetalTextureCacheFlush(p->cache, 0);
        }
        return true;
    }
}

void nj_metal_present_free(void *presenter_ptr) {
    @autoreleasepool {
        (void)CFBridgingRelease(presenter_ptr);
    }
}

// --- CADisplayLink Latch Timing (macOS 14+, phase lock #116) ---

#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wunguarded-availability-new"
@interface NJDisplayLink : NSObject {
@public
    os_unfair_lock lock;
    NJDisplayLatch latest;
}
@property (nonatomic, strong) CADisplayLink *link;
- (void)onDisplayLink:(CADisplayLink *)sender;
@end

@implementation NJDisplayLink
- (instancetype)init {
    self = [super init];
    if (self) {
        lock = OS_UNFAIR_LOCK_INIT;
        latest.timestamp_secs = 0.0;
        latest.target_timestamp_secs = 0.0;
        latest.duration_secs = 0.0;
        latest.valid = false;
    }
    return self;
}

- (void)onDisplayLink:(CADisplayLink *)sender {
    double ts = sender.timestamp;
    double target = sender.targetTimestamp;
    double dur = sender.duration;
    if (dur <= 0.0 && target > ts) {
        dur = target - ts;
    }
    os_unfair_lock_lock(&lock);
    latest.timestamp_secs = ts;
    latest.target_timestamp_secs = target;
    latest.duration_secs = dur;
    latest.valid = (ts > 0.0 && target >= ts && dur > 0.0);
    os_unfair_lock_unlock(&lock);
}

- (void)dealloc {
    if (_link) {
        [_link invalidate];
        _link = nil;
    }
}
@end

void *nj_display_link_new(void *cocoa_window) {
    @autoreleasepool {
        if (!cocoa_window) {
            return NULL;
        }
        if (nj_macos_14_or_newer()) {
            NSWindow *window = (__bridge NSWindow *)cocoa_window;
            if (![window respondsToSelector:@selector(displayLinkWithTarget:selector:)]) {
                return NULL;
            }
            NJDisplayLink *holder = [NJDisplayLink new];
            CADisplayLink *link = [window displayLinkWithTarget:holder selector:@selector(onDisplayLink:)];
            if (!link) {
                return NULL;
            }
            [link addToRunLoop:[NSRunLoop mainRunLoop] forMode:NSRunLoopCommonModes];
            holder.link = link;
            return (__bridge_retained void *)holder;
        }
        return NULL;
    }
}

bool nj_display_link_latest(void *link_ptr, NJDisplayLatch *out) {
    if (!link_ptr || !out) {
        return false;
    }
    NJDisplayLink *holder = (__bridge NJDisplayLink *)link_ptr;
    os_unfair_lock_lock(&holder->lock);
    *out = holder->latest;
    os_unfair_lock_unlock(&holder->lock);
    return out->valid;
}

double nj_display_link_media_time(void) {
    return CACurrentMediaTime();
}

void nj_display_link_free(void *link_ptr) {
    @autoreleasepool {
        if (!link_ptr) {
            return;
        }
        NJDisplayLink *holder = (__bridge NJDisplayLink *)link_ptr;
        if (holder.link) {
            [holder.link invalidate];
            holder.link = nil;
        }
        (void)CFBridgingRelease(link_ptr);
    }
}
#pragma clang diagnostic pop
