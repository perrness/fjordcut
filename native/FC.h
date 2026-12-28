// The boundary owns retained scene/player handles and malloc-allocated strings.
// Each C entry point is called from Rust, often outside AppKit's main run loop.
#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>
#import <CoreImage/CoreImage.h>
#import <ImageIO/ImageIO.h>
#import <CoreText/CoreText.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>

extern bool fc_english(void);
#define FCText(no,en) (fc_english() ? @en : @no)

typedef struct { const float *data; uint32_t size; } FCTable;
typedef bool (*FCProgress)(void *context, double fraction);

static inline NSString *String(const char *s) { return [NSString stringWithUTF8String:s]; }
static inline CMTime Time(int64_t ms) { return CMTimeMake(ms, 1000); }
static inline int64_t Millis(CMTime t) {
    return CMTIME_IS_NUMERIC(t) ? CMTimeConvertScale(t, 1000, kCMTimeRoundingMethod_RoundHalfAwayFromZero).value : 0;
}
// The file format and MCP use rounded milliseconds. Restore an exact
// rational frame boundary when it rounds to this same millisecond. Leave
// subframe edits and unrelated source times alone.
static inline CMTime FrameTime(int64_t ms, CMTime period) {
    CMTime label = Time(ms);
    if (!CMTIME_IS_NUMERIC(period) || period.value <= 0 || period.timescale <= 0) return label;
    double index = (double)ms * period.timescale / (1000.0 * period.value);
    if (index < 0 || index > INT32_MAX) return label;
    CMTime edge = CMTimeMultiply(period, (int32_t)llround(index));
    return Millis(edge) == ms ? edge : label;
}
static inline CMTimeRange VideoSpan(int64_t start, int64_t end, CMTime period) {
    return CMTimeRangeFromTimeToTime(FrameTime(start,period),FrameTime(end,period));
}
// Only cuts where whole-frame placement differs from adding rounded
// millisecond labels need conversion. Clamp to the same side of the cut
// in both directions, including a paused seek on the exact boundary.
typedef struct { int64_t edit, picture; } FCVideoBoundary;
static inline int64_t MapBoundary(NSData *changes, int64_t ms, BOOL toPicture) {
    if (!changes) return ms;
    const FCVideoBoundary *cuts=changes.bytes;
    NSUInteger n=changes.length/sizeof(*cuts), lo=0, hi=n;
    while (lo<hi) {
        NSUInteger mid=lo+(hi-lo)/2;
        int64_t from=toPicture ? cuts[mid].edit : cuts[mid].picture;
        if (from<ms) lo=mid+1; else hi=mid;
    }
    if (lo<n) {
        int64_t from=toPicture ? cuts[lo].edit : cuts[lo].picture;
        int64_t to=toPicture ? cuts[lo].picture : cuts[lo].edit;
        if (from==ms) return to;
        if (ms>=to) return to-1;
    }
    if (lo) {
        int64_t to=toPicture ? cuts[lo-1].picture : cuts[lo-1].edit;
        if (ms<to) return to;
    }
    return ms;
}
static inline CMTime PictureTime(int64_t ms, CMTime period, CMTime end) {
    CMTime time=FrameTime(ms,period);
    if (CMTIME_IS_NUMERIC(end) && CMTimeCompare(time,end)>=0) {
        return CMTimeMaximum(kCMTimeZero,CMTimeSubtract(end,CMTimeMake(1,60000)));
    }
    return time;
}
static inline NSError *Problem(NSString *s) {
    return [NSError errorWithDomain:@"Fjordcut" code:1 userInfo:@{NSLocalizedDescriptionKey:s ?: FCText("Ukjent mediefeil","Unknown media error")}];
}
static inline char *Answer(id obj) {
    NSData *data = [NSJSONSerialization dataWithJSONObject:obj options:NSJSONWritingFragmentsAllowed error:nil];
    NSString *s = [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
    return strdup(s.UTF8String ?: "{\"error\":\"Ugyldig mediesvar\"}");
}
static inline char *Failure(NSString *s) { return Answer(@{@"error":s ?: FCText("Kunne ikke lese mediet","Could not read media")}); }

AVURLAsset *Asset(NSString *path);
NSString *JPEG(CGImageRef image);

@interface FCGraphic : NSObject
@property (nonatomic) NSArray<CIImage *> *frames;
@property (nonatomic) NSArray<NSNumber *> *ends;
@property (nonatomic) int64_t loop;
+ (instancetype)load:(NSDictionary *)item size:(CGSize)size error:(NSError **)error;
- (CIImage *)frame:(int64_t)time;
@end

@interface FCInstruction : NSObject <AVVideoCompositionInstruction>
@property (nonatomic) CMTimeRange timeRange;
@property (nonatomic) CMTimeRange mainRange;
@property (nonatomic) NSUInteger clipIndex;
@property (nonatomic) NSArray<NSNumber *> *sources;
@property (nonatomic) CMPersistentTrackID track;
@property (nonatomic) CGAffineTransform transform;
@property (nonatomic) NSDictionary *clip;
@property (nonatomic) NSArray<NSDictionary *> *overlays;
@property (nonatomic) NSData *cube;
@property (nonatomic) uint32_t cubeSize;
// The player may replace only the visual instructions of a running shot.
// Each render request takes one strong snapshot. Export scenes are separate.
@property (atomic, strong) FCInstruction *live;
@property (atomic) uint64_t previewID;
@end

uint64_t FCNextPreview(void);
uint64_t FCCurrentPreview(void);
void fc_scopes_enable(bool enable);

@interface FCCompositor : NSObject <AVVideoCompositing>
@end

@interface FCScene : NSObject
@property (nonatomic) AVComposition *asset;
@property (nonatomic) AVVideoComposition *video;
@property (nonatomic) AVAudioMix *audio;
@property (nonatomic) NSData *timelineKey;
@property (nonatomic) NSDictionary *videoLayers;
@property (nonatomic) CGSize size;
@property (nonatomic) NSData *timeMap;
@property (nonatomic) double fps;
@property (nonatomic) CMTime duration;
@end
