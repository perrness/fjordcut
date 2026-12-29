#import "FC.h"
#import <Metal/Metal.h>
#import <os/lock.h>
#include <stdatomic.h>

@implementation FCInstruction
- (BOOL)enablePostProcessing { return NO; }
- (BOOL)containsTweening { return YES; }
- (NSArray *)requiredSourceTrackIDs { return self.sources ?: @[@(self.track)]; }
- (CMPersistentTrackID)passthroughTrackID { return kCMPersistentTrackID_Invalid; }
@end

static CGColorSpaceRef Rec709(void) {
    static CGColorSpaceRef color;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ color = CGColorSpaceCreateWithName(kCGColorSpaceITUR_709); });
    return color;
}

bool fc_has_metal(void) {
    @autoreleasepool { return MTLCreateSystemDefaultDevice() != nil; }
}

static CIContext *Context(void) {
    static CIContext *context;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        NSDictionary *opts = @{kCIContextWorkingColorSpace:(__bridge id)Rec709(),
            kCIContextWorkingFormat:@(kCIFormatRGBAh), kCIContextCacheIntermediates:@NO};
        id<MTLDevice> gpu = MTLCreateSystemDefaultDevice();
        context = gpu ? [CIContext contextWithMTLDevice:gpu options:opts] : [CIContext contextWithOptions:opts];
    });
    return context;
}

// One player in the desktop process. MCP frames and export instructions
// never have a preview ID, so a simultaneous render cannot pollute scopes.
// Only hold the latest preview buffer, and only while scopes are visible.
static os_unfair_lock scopeLock = OS_UNFAIR_LOCK_INIT;
static CVPixelBufferRef pendingFrame;
static int64_t pendingTime;
static uint64_t previewID;
static atomic_bool scopeEnabled;

uint64_t FCCurrentPreview(void) {
    os_unfair_lock_lock(&scopeLock);
    uint64_t identifier=previewID;
    os_unfair_lock_unlock(&scopeLock);
    return identifier;
}

uint64_t FCNextPreview(void) {
    os_unfair_lock_lock(&scopeLock);
    uint64_t identifier=++previewID;
    CVPixelBufferRef prior=pendingFrame;
    pendingFrame=NULL;
    os_unfair_lock_unlock(&scopeLock);
    if (prior) CVPixelBufferRelease(prior);
    return identifier;
}

void fc_scopes_enable(bool enable) {
    atomic_store(&scopeEnabled,enable);
    if (!enable) FCNextPreview();
}

static void OfferFrame(CVPixelBufferRef frame, uint64_t identifier, int64_t ms) {
    if (!identifier || !atomic_load(&scopeEnabled)) return;
    os_unfair_lock_lock(&scopeLock);
    CVPixelBufferRef prior=NULL;
    if (identifier==previewID && atomic_load(&scopeEnabled)) {
        prior=pendingFrame;
        pendingFrame=CVPixelBufferRetain(frame);
        pendingTime=ms;
    }
    os_unfair_lock_unlock(&scopeLock);
    if (prior) CVPixelBufferRelease(prior);
}

// Called by the scope worker. Upload no more than 256 x 144 RGBA samples.
bool fc_scopes_read(uint8_t *pixels, size_t length, int64_t *ms) {
    if (length!=256*144*4) return false;
    os_unfair_lock_lock(&scopeLock);
    CVPixelBufferRef frame=pendingFrame;
    pendingFrame=NULL;
    *ms=pendingTime;
    os_unfair_lock_unlock(&scopeLock);
    if (!frame) return false;
    @autoreleasepool { @try {
        CIImage *img=[CIImage imageWithCVPixelBuffer:frame];
        img=[img imageByApplyingTransform:CGAffineTransformMakeScale(256./img.extent.size.width,144./img.extent.size.height)];
        [Context() render:img toBitmap:pixels rowBytes:256*4 bounds:CGRectMake(0,0,256,144)
            format:kCIFormatRGBA8 colorSpace:Rec709()];
        return true;
    } @catch (NSException *ex) {
        return false;
    } @finally { CVPixelBufferRelease(frame); } }
}

static double Fade(NSDictionary *item, int64_t local, int64_t duration) {
    double start = [item[@"fade_in_ms"] doubleValue], end = [item[@"fade_out_ms"] doubleValue];
    double v = (start > 0 && local < start) ? local/start : 1.;
    if (end > 0) v = MIN(v,(duration-local)/end);
    return MAX(0.,v);
}

static CIImage *Opacity(CIImage *image, double alpha) {
    if (alpha>=1.) return image;
    return [image imageByApplyingFilter:@"CIColorMatrix" withInputParameters:@{
        @"inputAVector":[CIVector vectorWithX:0 Y:0 Z:0 W:alpha]
    }];
}

static CIImage *GradeFrame(CIImage *frame, NSData *cube, NSUInteger dimension, double vignette, CGRect bounds) {
    CGFloat w=bounds.size.width,h=bounds.size.height;
    if (cube) {
        // A LUT can turn transparent black into opaque colour. Keep the
        // compositing footprint of a letterboxed shot or picture-in-picture.
        CIImage *source = frame;
        frame = [frame imageByApplyingFilter:@"CIColorCube" withInputParameters:@{
            @"inputCubeDimension":@(dimension), @"inputCubeData":cube
        }];
        // The cube reports the original extent, so cropping to that same
        // rect can be elided. Use the sampled alpha as the coverage mask.
        frame = [frame imageByApplyingFilter:@"CISourceInCompositing"
                  withInputParameters:@{kCIInputBackgroundImageKey:source}];
    }
    if (vignette > 0.) {
        // Anchor falloff to the output diagonal, so a 4K master and a
        // small preview shade the same area. The centre stays untouched.
        CIImage *shade = [CIFilter filterWithName:@"CIRadialGradient" withInputParameters:@{
            kCIInputCenterKey:[CIVector vectorWithX:CGRectGetMidX(bounds) Y:CGRectGetMidY(bounds)],
            @"inputRadius0":@(MIN(w,h)*0.18), @"inputRadius1":@(hypot(w,h)*0.5),
            @"inputColor0":CIColor.clearColor,
            @"inputColor1":[CIColor colorWithRed:0 green:0 blue:0 alpha:vignette*0.68]
        }].outputImage;
        shade = [shade imageByCroppingToRect:frame.extent];
        frame = [shade imageByCompositingOverImage:frame];
    }
    return frame;
}

// Offset the crop the user sees, even when the selected point is too
// close to a source edge to be centered.
static double OffsetPan(double automatic, double offset) {
    double visible = fmin(1, fmax(-1, automatic));
    return fmin(1, fmax(-1, visible + offset));
}

// All instructions for a shot (including segments under an overlay) share
// one clock. Hold the nearest end when a trim extends past the analysis.
static CGPoint Pan(FCInstruction *instruction, CMTime time) {
    NSDictionary *clip = instruction.clip;
    NSArray *keys = clip[@"motion"];
    if (!keys.count) return CGPointMake([clip[@"pan_x"] doubleValue], [clip[@"pan_y"] doubleValue]);
    double t = CMTimeGetSeconds(CMTimeSubtract(time, instruction.mainRange.start));
    NSUInteger low = 0, high = keys.count;
    while (low < high) {
        NSUInteger mid = (low + high) / 2;
        if ([keys[mid][0] doubleValue] < t) low = mid + 1;
        else high = mid;
    }
    NSArray *a = keys[low ? low-1 : 0], *b = keys[MIN(low, keys.count-1)];
    double f = a == b ? 0 : (t - [a[0] doubleValue]) / ([b[0] doubleValue] - [a[0] doubleValue]);
    double x = (1-f)*[a[1] doubleValue] + f*[b[1] doubleValue];
    double y = (1-f)*[a[2] doubleValue] + f*[b[2] doubleValue];
    return CGPointMake(OffsetPan(x, [clip[@"pan_x"] doubleValue]),
                       OffsetPan(y, [clip[@"pan_y"] doubleValue]));
}

static CIImage *Compose(FCInstruction *instruction, CIImage *frame, CGRect bounds,
                        AVAsynchronousVideoCompositionRequest *request) {
    CMTime time=request.compositionTime;
    CGFloat w = bounds.size.width, h = bounds.size.height;
    NSDictionary *clip = instruction.clip;
    // AVFoundation's preferredTransform uses top-left coordinates. Core Image
    // uses bottom-left coordinates. Recentering below also accounts for translation.
    CGAffineTransform t = instruction.transform;
    frame = [frame imageByApplyingTransform:CGAffineTransformMake(t.a,-t.b,-t.c,t.d,0,0)];
    CGRect extent = frame.extent;
    CGFloat sx=w/extent.size.width, sy=h/extent.size.height;
    CGFloat scale = ([clip[@"fill"] boolValue] ? MAX(sx,sy) : MIN(sx,sy)) * [clip[@"zoom"] doubleValue];
    CGPoint pan = Pan(instruction, time);
    CGFloat x = (w-extent.size.width*scale)*(1+pan.x)/2 - extent.origin.x*scale;
    CGFloat y = (h-extent.size.height*scale)*(1-pan.y)/2 - extent.origin.y*scale;
    frame = [frame imageByApplyingTransform:CGAffineTransformMake(scale,0,0,scale,x,y)];
    frame = [frame imageByCroppingToRect:CGRectIntersection(bounds,frame.extent)];
    frame=GradeFrame(frame,instruction.cube,instruction.cubeSize,[clip[@"grade"][@"vignette"] doubleValue],bounds);
    int64_t now = Millis(time);
    double fade = Fade(clip, now-Millis(instruction.mainRange.start), Millis(instruction.mainRange.duration));
    CIImage *black = [[CIImage imageWithColor:CIColor.blackColor] imageByCroppingToRect:bounds];
    frame = [Opacity(frame,fade) imageByCompositingOverImage:black];
    for (NSDictionary *item in instruction.overlays) {
        int64_t local = now - [item[@"at_ms"] longLongValue], length = [item[@"duration_ms"] longLongValue];
        if (local<0 || local>=length) continue;
        CIImage *top;
        if (item[@"track"]) {
            CVPixelBufferRef layer=[request sourceFrameByTrackID:[item[@"track"] intValue]];
            if (!layer) return nil;
            CGAffineTransform transform;
            [item[@"transform"] getValue:&transform size:sizeof(transform)];
            top=[[CIImage imageWithCVPixelBuffer:layer] imageByApplyingTransform:
                CGAffineTransformMake(transform.a,-transform.b,-transform.c,transform.d,0,0)];
        } else {
            NSError *error;
            FCGraphic *graphic = item[@"graphic"] ?: [FCGraphic load:item size:bounds.size error:&error];
            if (!graphic) return nil;
            top=[graphic frame:local + [item[@"offset_ms"] longLongValue]];
        }
        CGFloat factor = w*[item[@"width"] doubleValue]/top.extent.size.width;
        CGFloat tx = w*[item[@"x"] doubleValue] - factor*CGRectGetMidX(top.extent);
        CGFloat ty = h*(1-[item[@"y"] doubleValue]) - factor*CGRectGetMidY(top.extent);
        top = [top imageByApplyingTransform:CGAffineTransformMake(factor,0,0,factor,tx,ty)];
        if (item[@"track"]) {
            top=GradeFrame(top,item[@"data"],[item[@"dimension"] unsignedIntegerValue],
                           [item[@"grade"][@"vignette"] doubleValue],top.extent);
        }
        double opacity = [item[@"opacity"] doubleValue]*Fade(item,local,length);
        frame = [Opacity(top,opacity) imageByCompositingOverImage:frame];
    }
    return [frame imageByCroppingToRect:bounds];
}

#ifdef FC_UI_TEST
#include <stdatomic.h>
static atomic_uint_fast64_t frameCount;
static atomic_int lastExposure;
static atomic_int_fast64_t lastTime;
int64_t fc_test_at(void) {return atomic_load(&lastTime);}
static atomic_uint_fast64_t gradeCount;
uint64_t fc_test_grades(void) {return atomic_load(&gradeCount);}
uint64_t fc_test_frames(void) {return atomic_load(&frameCount);}
int fc_test_exposure(void) {return atomic_load(&lastExposure);}
#endif

@implementation FCCompositor
- (NSDictionary *)sourcePixelBufferAttributes {
    return @{ (id)kCVPixelBufferPixelFormatTypeKey:@[
        @(kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange), @(kCVPixelFormatType_420YpCbCr10BiPlanarFullRange),
        @(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange), @(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange),
        @(kCVPixelFormatType_32BGRA)], (id)kCVPixelBufferMetalCompatibilityKey:@YES };
}
- (NSDictionary *)requiredPixelBufferAttributesForRenderContext { return self.sourcePixelBufferAttributes; }
- (void)renderContextChanged:(AVVideoCompositionRenderContext *)context { (void)context; }

- (void)startVideoCompositionRequest:(AVAsynchronousVideoCompositionRequest *)request {
    @autoreleasepool {
        FCInstruction *instruction = (FCInstruction *)request.videoCompositionInstruction;
        instruction = instruction.live ?: instruction;
        CVPixelBufferRef source = [request sourceFrameByTrackID:instruction.track];
        if (!source) { [request finishWithError:Problem(FCText("Videobildet mangler","Missing video frame"))]; return; }
        CVPixelBufferRef out = [request.renderContext newPixelBuffer];
        if (!out) { [request finishWithError:Problem(FCText("Ikke nok minne til videobildet","Insufficient memory to render the frame"))]; return; }
        @try {
            CIImage *image = [CIImage imageWithCVPixelBuffer:source];
            CGRect bounds = CGRectMake(0,0,CVPixelBufferGetWidth(out),CVPixelBufferGetHeight(out));
            CIImage *result = Compose(instruction,image,bounds,request);
            if (!result) {
                [request finishWithError:Problem(FCText("Et videolag mangler bilde","Missing video layer frame"))];
                return;
            }
            [Context() render:result toCVPixelBuffer:out bounds:bounds colorSpace:Rec709()];
            OfferFrame(out,instruction.previewID,Millis(request.compositionTime));
            [request finishWithComposedVideoFrame:out];
#ifdef FC_UI_TEST
            int exposure = (int)lround([instruction.clip[@"grade"][@"exposure"] doubleValue]*10000.);
            if (atomic_exchange(&lastExposure,exposure)!=exposure) atomic_fetch_add(&gradeCount,1);
            atomic_store(&lastTime,Millis(request.compositionTime));
            atomic_fetch_add(&frameCount,1);
#endif
        } @catch (NSException *ex) {
            [request finishWithError:Problem(ex.reason)];
        } @finally { CVPixelBufferRelease(out); }
    }
}
@end
