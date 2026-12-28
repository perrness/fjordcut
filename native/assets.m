#import "FC.h"
#import <Vision/Vision.h>

AVURLAsset *Asset(NSString *path) {
    return [AVURLAsset URLAssetWithURL:[NSURL fileURLWithPath:path] options:@{
        AVURLAssetPreferPreciseDurationAndTimingKey:@YES,
        AVURLAssetAllowsCellularAccessKey:@NO,
    }];
}

NSString *JPEG(CGImageRef image) {
    NSMutableData *data = [NSMutableData data];
    CGImageDestinationRef dest = CGImageDestinationCreateWithData((__bridge CFMutableDataRef)data, CFSTR("public.jpeg"), 1, NULL);
    if (!dest) return nil;
    CGImageDestinationAddImage(dest, image, (__bridge CFDictionaryRef)@{
        (id)kCGImageDestinationLossyCompressionQuality:@0.87
    });
    BOOL ok = CGImageDestinationFinalize(dest);
    CFRelease(dest);
    return ok ? [data base64EncodedStringWithOptions:0] : nil;
}

static int64_t FrameDelay(CGImageSourceRef source, size_t i) {
    NSDictionary *p = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(source, i, NULL));
    NSDictionary *gif = p[(id)kCGImagePropertyGIFDictionary];
    NSNumber *t = gif[(id)kCGImagePropertyGIFUnclampedDelayTime] ?: gif[(id)kCGImagePropertyGIFDelayTime];
    return t.doubleValue < 0.011 ? 100 : llround(t.doubleValue*1000);
}

char *fc_probe(const char *file, bool still) {
    @autoreleasepool { @try {
        NSString *path = String(file);
        if (still) {
            CGImageSourceRef src = CGImageSourceCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:path],NULL);
            if (!src) return Failure(FCText("Ukjent bildeformat","Unrecognized image type"));
            size_t n = CGImageSourceGetCount(src);
            NSDictionary *p = n ? CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(src,0,NULL)) : nil;
            BOOL gif = [(__bridge NSString *)CGImageSourceGetType(src) isEqualToString:@"com.compuserve.gif"];
            int64_t duration = 0;
            if (gif && n <= 2000) {
                for (size_t i=0; i<n; ++i) duration += FrameDelay(src,i);
            }
            CFRelease(src);
            if (!p || (gif && n > 2000)) return Failure(FCText("Ugyldig bilde eller GIF med over 2000 bilder","Invalid image or GIF over 2000 frames"));
            return Answer(@{@"kind": gif ? @"gif" : @"image", @"duration_ms":@(duration),
                @"width":p[(id)kCGImagePropertyPixelWidth] ?: @0, @"height":p[(id)kCGImagePropertyPixelHeight] ?: @0,
                @"fps":@0, @"has_audio":@NO});
        }
        AVURLAsset *asset = Asset(path);
        AVAssetTrack *video = [asset tracksWithMediaType:AVMediaTypeVideo].firstObject;
        AVAssetTrack *audio = [asset tracksWithMediaType:AVMediaTypeAudio].firstObject;
        if ((!video && !audio) || !asset.playable || asset.hasProtectedContent ||
            (video && !video.decodable) || (audio && !audio.decodable))
            return Failure([NSString stringWithFormat:FCText("Kan ikke spille av %@","Cannot play %@"), path.lastPathComponent]);
        AVAssetTrack *track = video ?: audio;
        int64_t duration = Millis(track.timeRange.duration);
        // Some MP4 edit lists pad the movie length up to the next whole
        // millisecond. Do not interpret that padding as a new video frame.
        if (video && track.timeRange.duration.timescale == 1000 && duration > 1) {
            CMTime period = track.minFrameDuration;
            CMTime edge = FrameTime(duration-1,period);
            if (CMTIME_IS_NUMERIC(period) && period.value>0 &&
                CMTimeCompare(edge,Time(duration-1)) > 0) duration = Millis(edge);
        }
        if (duration <= 0) return Failure(FCText("Filen har ingen varighet","The file has no duration"));
        CGSize size = video ? CGSizeApplyAffineTransform(video.naturalSize,video.preferredTransform) : CGSizeZero;
        return Answer(@{@"kind":video ? @"video" : @"audio", @"duration_ms":@(duration),
            @"width":@(lround(fabs(size.width))), @"height":@(lround(fabs(size.height))),
            @"fps":@(video.nominalFrameRate), @"has_audio":audio ? @YES : @NO});
    } @catch (NSException *ex) { return Failure(ex.reason); } }
}

// Scanning a long recording should not re-open its file and sample tables
// for every still. One generator per source is owned by the scanning worker.
@interface FCSampler : NSObject
@property (nonatomic) AVAssetImageGenerator *generator;
@property (nonatomic) VNClassifyImageRequest *classifier;
@property (nonatomic) CMTime start, period, duration;
@end
@implementation FCSampler
@end

static FCSampler *OpenSampler(NSString *path, uint32_t maxSize, bool exact) {
    AVURLAsset *asset = Asset(path);
    AVAssetTrack *track = [asset tracksWithMediaType:AVMediaTypeVideo].firstObject;
    if (!track) return nil;
    AVAssetImageGenerator *gen = [AVAssetImageGenerator assetImageGeneratorWithAsset:asset];
    gen.appliesPreferredTrackTransform = YES;
    gen.maximumSize = CGSizeMake(maxSize,maxSize);
    // Allow fast thumbnail selection during scanning and library skims.
    // A direct source inspection needs the actual requested picture.
    gen.requestedTimeToleranceBefore = exact ? kCMTimeZero : Time(50);
    gen.requestedTimeToleranceAfter = exact ? kCMTimeZero : Time(50);
    FCSampler *sampler = [FCSampler new];
    sampler.generator = gen;
    sampler.start = track.timeRange.start;
    sampler.duration = track.timeRange.duration;
    sampler.period = exact ? track.minFrameDuration : kCMTimeInvalid;
    return sampler;
}

void *fc_sampler_open(const char *file, uint32_t width, bool exact) {
    @autoreleasepool { @try {
        return (__bridge_retained void *)OpenSampler(String(file),width,exact);
    } @catch (NSException *ex) { return NULL; } }
}

void fc_sampler_drop(void *sampler) {
    @autoreleasepool { CFRelease(sampler); }
}

// Reuse the small still from the contact sheet. No recognition of
// individual people, OCR or network service is involved.
char *fc_tags(void *handle, const char *jpg) {
    @autoreleasepool { @try {
        FCSampler *s = (__bridge FCSampler *)handle;
        if (!s.classifier) s.classifier=[VNClassifyImageRequest new];
        NSData *data = [[NSData alloc] initWithBase64EncodedString:String(jpg) options:0];
        VNImageRequestHandler *request = [[VNImageRequestHandler alloc] initWithData:data options:@{}];
        NSError *error;
        if (![request performRequests:@[s.classifier] error:&error]) return Failure(error.localizedDescription);
        NSMutableArray *tags=[NSMutableArray array];
        for (VNClassificationObservation *result in s.classifier.results) {
            if (result.confidence >= 0.22f) [tags addObject:result.identifier];
            if (tags.count==16) break;
        }
        return Answer(tags);
    } @catch (NSException *ex) { return Failure(ex.reason); } }
}

static char *Sample(FCSampler *s, int64_t at) {
    if (!s) return Failure(FCText("Fant ikke video","No video track"));
    NSError *error;
    CMTime local=FrameTime(at,s.period);
    if (CMTimeCompare(local,s.duration)>=0) local=Time(at);
    CGImageRef image = [s.generator copyCGImageAtTime:CMTimeAdd(s.start,local) actualTime:nil error:&error];
    if (!image) return Failure(error.localizedDescription);
    NSString *jpg = JPEG(image);
    CGImageRelease(image);
    return jpg ? Answer(jpg) : Failure(FCText("Kunne ikke lage miniatyr","Could not create thumbnail"));
}

char *fc_sample(void *handle, int64_t at) {
    @autoreleasepool { @try {
        return Sample((__bridge FCSampler *)handle,at);
    } @catch (NSException *ex) { return Failure(ex.reason); } }
}

char *fc_thumbnail(const char *file, bool still, int64_t at, uint32_t maxSize) {
    @autoreleasepool { @try {
        NSString *path = String(file);
        CGImageRef image = NULL;
        NSError *error;
        if (still) {
            CGImageSourceRef src = CGImageSourceCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:path],NULL);
            if (!src) return Failure(FCText("Kunne ikke åpne bilde","Could not open image"));
            size_t index = 0;
            if (at > 0 && [(__bridge NSString *)CGImageSourceGetType(src) isEqualToString:@"com.compuserve.gif"]) {
                size_t count = CGImageSourceGetCount(src);
                int64_t end = 0;
                while (index+1 < count && (end += FrameDelay(src,index)) <= at) ++index;
            }
            image = CGImageSourceCreateThumbnailAtIndex(src,index,(__bridge CFDictionaryRef)@{
                (id)kCGImageSourceCreateThumbnailFromImageAlways:@YES,
                (id)kCGImageSourceCreateThumbnailWithTransform:@YES,
                (id)kCGImageSourceThumbnailMaxPixelSize:@(maxSize)
            });
            CFRelease(src);
        } else {
            return Sample(OpenSampler(path,maxSize,false),at);
        }
        if (!image) return Failure(error.localizedDescription);
        NSString *s = JPEG(image);
        CGImageRelease(image);
        return s ? Answer(s) : Failure(FCText("Kunne ikke lage miniatyr","Could not create thumbnail"));
    } @catch (NSException *ex) { return Failure(ex.reason); } }
}

// Fixed-size timeline waveform or a bounded envelope for tempo analysis.
char *fc_waveform(const char *file, bool rhythm) {
    @autoreleasepool { @try {
        AVURLAsset *asset = Asset(String(file));
        AVAssetTrack *track = [asset tracksWithMediaType:AVMediaTypeAudio].firstObject;
        if (!track) return Failure(FCText("Lydspor mangler","Missing audio track"));
        NSError *error;
        AVAssetReader *reader = [[AVAssetReader alloc] initWithAsset:asset error:&error];
        AVAssetReaderTrackOutput *out = [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:track outputSettings:@{
            AVFormatIDKey:@(kAudioFormatLinearPCM), AVLinearPCMBitDepthKey:@16,
            AVLinearPCMIsFloatKey:@NO, AVLinearPCMIsNonInterleaved:@NO, AVLinearPCMIsBigEndianKey:@NO
        }];
        if (![reader canAddOutput:out]) return Failure(FCText("Lydformatet kan ikke leses","Cannot read the audio format"));
        [reader addOutput:out];
        // Match thumbnails and the timeline even if the audio starts later
        // or stops earlier than the picture.
        AVAssetTrack *reference = [asset tracksWithMediaType:AVMediaTypeVideo].firstObject ?: track;
        double duration = CMTimeGetSeconds(reference.timeRange.duration);
        if (!isfinite(duration) || duration <= 0) return Failure(FCText("Ugyldig varighet","Invalid duration"));
        if (rhythm) {
            duration = MIN(90.,duration);
            reader.timeRange = CMTimeRangeMake(reference.timeRange.start,CMTimeMakeWithSeconds(duration,60000));
        }
        if (![reader startReading]) return Failure(reader.error.localizedDescription);
        int peaks[9000] = {};
        int bins = rhythm ? MIN(9000,(int)ceil(duration*100.)) : 256;
        CMSampleBufferRef sample;
        while ((sample = [out copyNextSampleBuffer])) {
            CMBlockBufferRef buf = CMSampleBufferGetDataBuffer(sample);
            size_t bytes = 0;
            char *ptr = NULL;
            if (buf && CMBlockBufferGetDataPointer(buf,0,&bytes,NULL,&ptr) == kCMBlockBufferNoErr) {
                double start = CMTimeGetSeconds(CMTimeSubtract(CMSampleBufferGetPresentationTimeStamp(sample),reference.timeRange.start));
                double span = CMTimeGetSeconds(CMSampleBufferGetDuration(sample));
                if (!isfinite(span)) span = 0;
                for (size_t n=0; n+1<bytes; n+=2) {
                    double position = (start+span*n/bytes) / duration;
                    if (position >= 0 && position < 1) {
                        int idx = MIN(bins-1, (int)((rhythm ? 100.*duration : 256.) * position));
                        peaks[idx] = MAX(peaks[idx], abs((int)*(int16_t *)(ptr+n)));
                    }
                }
            }
            CFRelease(sample);
        }
        if (reader.status == AVAssetReaderStatusFailed) return Failure(reader.error.localizedDescription);
        NSMutableArray *values = [NSMutableArray array];
        for (int i=0;i<bins;i++) [values addObject:@(peaks[i]/32768.)];
        return Answer(values);
    } @catch (NSException *ex) { return Failure(ex.reason); } }
}

static CGImageRef TitleImage(NSString *text, NSString *style, CGSize canvas) CF_RETURNS_RETAINED {
    BOOL label = [style isEqualToString:@"label"];
    BOOL postcard = [style isEqualToString:@"postcard"];
    CTFontRef font = CTFontCreateWithName(postcard ? CFSTR("Georgia-Italic") : CFSTR("HelveticaNeue-Bold"), 128, NULL);
    CGColorRef white = CGColorCreateGenericRGB(1,1,1,1);
    NSDictionary *attrs = @{(id)kCTFontAttributeName:(__bridge id)font, (id)kCTForegroundColorAttributeName:(__bridge id)white};
    NSMutableArray *lines = [NSMutableArray array];
    CGFloat width = 1;
    for (NSString *line in [text componentsSeparatedByString:@"\n"]) {
        NSAttributedString *s = [[NSAttributedString alloc] initWithString:line attributes:attrs];
        CTLineRef l = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)s);
        width = MAX(width,CTLineGetTypographicBounds(l,NULL,NULL,NULL));
        [lines addObject:CFBridgingRelease(l)];
    }
    width += 108;
    // A short reply and a full sentence should have the same type size.
    // Keep the bar tight around the text and pad with transparent pixels.
    CGFloat bar = width;
    if (canvas.width > 0) {
        CGFloat em = canvas.width > canvas.height ? 27 : canvas.width < canvas.height ? 17 : 22;
        width = MAX(width, 128 * em);
    }
    CGFloat height = lines.count * 166.0 + 32;
    CGFloat scale = MIN(2., 4096. / MAX(width,height));
    if (canvas.width > 0) scale = MIN(scale, MAX(1024., canvas.width * 1.2) / width);
    CGColorSpaceRef rgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef ctx = CGBitmapContextCreate(NULL, ceil(width*scale), ceil(height*scale), 8, 0, rgb, (CGBitmapInfo)kCGImageAlphaPremultipliedLast);
    CGColorSpaceRelease(rgb);
    CGColorRelease(white);
    CFRelease(font);
    if (!ctx) return NULL;
    CGContextScaleCTM(ctx,scale,scale);
    if (label) {
        CGContextSetRGBFillColor(ctx,0.035,0.055,0.085,0.78);
        CGPathRef box = CGPathCreateWithRoundedRect(CGRectMake((width-bar)/2,0,bar,height),28,28,NULL);
        CGContextAddPath(ctx,box);
        CGContextFillPath(ctx);
        CGPathRelease(box);
    } else {
        CGColorRef shadow = CGColorCreateGenericRGB(0,0,0,0.68);
        CGContextSetShadowWithColor(ctx,CGSizeMake(0,-5),12,shadow);
        CGColorRelease(shadow);
    }
    for (NSUInteger i=0;i<lines.count;i++) {
        CTLineRef l = (__bridge CTLineRef)lines[i];
        CGFloat x = (width - CTLineGetTypographicBounds(l,NULL,NULL,NULL))/2.;
        CGContextSetTextPosition(ctx,x,55.+(lines.count-1-i)*166.);
        CTLineDraw(l,ctx);
    }
    CGImageRef result = CGBitmapContextCreateImage(ctx);
    CGContextRelease(ctx);
    return result;
}

@implementation FCGraphic
+ (instancetype)load:(NSDictionary *)item size:(CGSize)size error:(NSError **)error {
    static NSCache *cache;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ cache = [NSCache new]; cache.totalCostLimit = 192*1024*1024; });
    NSString *path = item[@"path"];
    CGSize canvas = [item[@"subtitle"] boolValue] ? size : CGSizeZero;
    NSInteger limit = MAX(size.width,size.height);
    NSArray *key;
    if (path) {
        NSDictionary *attr = [[NSFileManager defaultManager] attributesOfItemAtPath:path error:error];
        if (!attr) return nil;
        key = @[path,attr.fileModificationDate,@(limit)];
    } else {
        key = @[item[@"text"],item[@"style"],@(canvas.width),@(canvas.height)];
    }
    FCGraphic *cached = [cache objectForKey:key];
    if (cached) return cached;
    FCGraphic *graphic = [FCGraphic new];
    NSMutableArray *frames = [NSMutableArray array];
    NSMutableArray *ends = [NSMutableArray array];
    CGImageSourceRef src = NULL;
    size_t n = 1;
    if (path) {
        src = CGImageSourceCreateWithURL((__bridge CFURLRef)[NSURL fileURLWithPath:path], NULL);
        if (!src) { *error = Problem(FCText("Kan ikke åpne grafikk","Could not open graphic")); return nil; }
        if ([(__bridge NSString *)CGImageSourceGetType(src) isEqualToString:@"com.compuserve.gif"])
            n = CGImageSourceGetCount(src);
        if (n == 0 || n>2000) { CFRelease(src); *error = Problem(FCText("Ugyldig antall GIF-bilder","Invalid GIF frame count")); return nil; }
        // Bound the decoded size of a single looping GIF to about 128 MiB.
        if (n>1) limit = MIN(limit, (NSInteger)sqrt(128.*1024.*1024./(4.*n)));
    }
    NSUInteger cost = 0;
    for (size_t i=0;i<n;i++) {
        @autoreleasepool {
            CGImageRef image = src ? CGImageSourceCreateThumbnailAtIndex(src,i,(__bridge CFDictionaryRef)@{
                (id)kCGImageSourceCreateThumbnailFromImageAlways:@YES, (id)kCGImageSourceCreateThumbnailWithTransform:@YES,
                (id)kCGImageSourceThumbnailMaxPixelSize:@(limit)
            }) : TitleImage(item[@"text"],item[@"style"],canvas);
            if (!image) {
                if (src) CFRelease(src);
                *error = Problem(FCText("Kunne ikke lage grafikk","Could not create graphic"));
                return nil;
            }
            cost += CGImageGetBytesPerRow(image) * CGImageGetHeight(image);
            [frames addObject:[CIImage imageWithCGImage:image]];
            CGImageRelease(image);
            graphic.loop += n > 1 ? FrameDelay(src,i) : 1;
            [ends addObject:@(graphic.loop)];
        }
    }
    if (src) CFRelease(src);
    graphic.frames = frames;
    graphic.ends = ends;
    [cache setObject:graphic forKey:key cost:cost];
    return graphic;
}

- (CIImage *)frame:(int64_t)time {
    int64_t offset = time % self.loop;
    NSUInteger lo=0, hi=self.frames.count;
    while (lo<hi) {
        NSUInteger mid = lo+(hi-lo)/2;
        if (self.ends[mid].longLongValue > offset) hi=mid;
        else lo=mid+1;
    }
    return self.frames[lo];
}
@end
