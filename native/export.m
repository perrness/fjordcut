#import "FC.h"
#import <VideoToolbox/VideoToolbox.h>

// Only the lifetime of an explicit movie export requests idle sleep
// prevention. Analysis and review may pause when the Mac goes to sleep.
void *fc_begin_activity(bool render) {
    @autoreleasepool {
        NSActivityOptions options = render ? NSActivityUserInitiated : NSActivityUserInitiatedAllowingIdleSystemSleep;
        id token = [NSProcessInfo.processInfo beginActivityWithOptions:options
            reason:render ? FCText("Eksporterer film", "Exporting movie") : FCText("Analyserer video", "Analysing footage")];
        return (__bridge_retained void *)token;
    }
}

void fc_end_activity(void *token) {
    @autoreleasepool {
        if (token) [NSProcessInfo.processInfo endActivity:CFBridgingRelease(token)];
    }
}

// 0 AVC, 1 HEVC Main 10, 2 ProRes 422, 3 ProRes 422 HQ.
static NSDictionary *Settings(FCScene *scene, uint32_t mode, double factor, uint32_t youtube) {
    BOOL tenBit = mode == 1;
    AVVideoCodecType codec = mode == 3 ? AVVideoCodecTypeAppleProRes422HQ :
        (mode == 2 ? AVVideoCodecTypeAppleProRes422 : (tenBit ? AVVideoCodecTypeHEVC : AVVideoCodecTypeH264));
    double pixels = scene.size.width * scene.size.height;
    double rate = youtube ? youtube : factor * pixels * (tenBit ? 6.5 : 9.) * MAX(1.,scene.fps/34.);
    NSString *profile = tenBit ? (__bridge NSString *)kVTProfileLevel_HEVC_Main10_AutoLevel : AVVideoProfileLevelH264HighAutoLevel;
    NSMutableDictionary *settings = [@{
        AVVideoCodecKey:codec,
        AVVideoWidthKey:@(scene.size.width), AVVideoHeightKey:@(scene.size.height),
        AVVideoColorPropertiesKey:@{
            AVVideoColorPrimariesKey: AVVideoColorPrimaries_ITU_R_709_2,
            AVVideoTransferFunctionKey: AVVideoTransferFunction_ITU_R_709_2,
            AVVideoYCbCrMatrixKey: AVVideoYCbCrMatrix_ITU_R_709_2,
        },
    } mutableCopy];
    if (mode < 2) {
        settings[AVVideoCompressionPropertiesKey] = @{
            AVVideoAverageBitRateKey:@(lround(rate)), AVVideoProfileLevelKey:profile,
            AVVideoExpectedSourceFrameRateKey:@(scene.fps),
            AVVideoMaxKeyFrameIntervalKey:@(lround(scene.fps*(youtube ? 0.5 : 2.))),
        };
    }
    return settings;
}

static NSString *Describe(NSError *error) {
    if (!error) return FCText("Kunne ikke fullføre videoen","Could not finish the video");
    return [NSString stringWithFormat:@"%@ (%@ %ld) %@",error.localizedDescription,error.domain,
        (long)error.code,error.localizedFailureReason ?: @""];
}

static NSDictionary *AudioPCM(void) {
    return @{AVFormatIDKey:@(kAudioFormatLinearPCM), AVSampleRateKey:@48000, AVNumberOfChannelsKey:@2,
        AVLinearPCMBitDepthKey:@16, AVLinearPCMIsFloatKey:@NO, AVLinearPCMIsNonInterleaved:@NO, AVLinearPCMIsBigEndianKey:@NO};
}

static AVAssetReaderAudioMixOutput *AudioReader(FCScene *scene) {
    AVAssetReaderAudioMixOutput *out = [AVAssetReaderAudioMixOutput assetReaderAudioMixOutputWithAudioTracks:[scene.asset tracksWithMediaType:AVMediaTypeAudio]
        audioSettings:AudioPCM()];
    out.audioMix = scene.audio;
    out.audioTimePitchAlgorithm = AVAudioTimePitchAlgorithmSpectral;
    out.alwaysCopiesSampleData = NO;
    return out;
}

static AVAssetReaderVideoCompositionOutput *VideoReader(FCScene *scene, BOOL tenBit) {
    OSType pixel = tenBit ? kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange : kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange;
    AVAssetReaderVideoCompositionOutput *frames =
        [AVAssetReaderVideoCompositionOutput assetReaderVideoCompositionOutputWithVideoTracks:[scene.asset tracksWithMediaType:AVMediaTypeVideo]
        videoSettings:@{ (id)kCVPixelBufferPixelFormatTypeKey:@(pixel), (id)kCVPixelBufferIOSurfacePropertiesKey:@{} }];
    frames.videoComposition = scene.video;
    frames.alwaysCopiesSampleData = NO;
    return frames;
}

static char *Export(FCScene *scene, NSString *path, uint32_t mode, BOOL mov, double factor, uint32_t youtube, FCProgress progress, void *ctx) {
    NSError *error;
    AVAssetReader *reader = [[AVAssetReader alloc] initWithAsset:scene.asset error:&error];
    if (!reader) return Failure(Describe(error));
    reader.timeRange = CMTimeRangeMake(kCMTimeZero, scene.duration);
    AVAssetWriter *writer = [[AVAssetWriter alloc] initWithURL:[NSURL fileURLWithPath:path] fileType:(mov ? AVFileTypeQuickTimeMovie : AVFileTypeMPEG4) error:&error];
    if (!writer) return Failure(Describe(error));
    writer.shouldOptimizeForNetworkUse = YES;
    AVAssetReaderVideoCompositionOutput *frames = VideoReader(scene, mode != 0);
    AVAssetWriterInput *video = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeVideo outputSettings:Settings(scene,mode,factor,youtube)];
    video.mediaTimeScale = 60000;
    if (![reader canAddOutput:frames] || ![writer canAddInput:video]) return Failure(FCText("Videoformatet støttes ikke","Unsupported video format"));
    [reader addOutput:frames];
    [writer addInput:video];
    AVAssetReaderAudioMixOutput *samples;
    AVAssetWriterInput *audio;
    if (scene.audio) {
        samples = AudioReader(scene);
        NSDictionary *encoding = mode >= 2 ? AudioPCM() : @{
            AVFormatIDKey:@(kAudioFormatMPEG4AAC), AVSampleRateKey:@48000, AVNumberOfChannelsKey:@2, AVEncoderBitRateKey:@(youtube ? 320000 : 256000)
        };
        audio = [AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeAudio outputSettings:encoding];
        if (![reader canAddOutput:samples] || ![writer canAddInput:audio]) return Failure(FCText("Lydformatet støttes ikke","Unsupported audio format"));
        [reader addOutput:samples];
        [writer addInput:audio];
    }
    if (![writer startWriting]) return Failure(Describe(writer.error));
    [writer startSessionAtSourceTime:kCMTimeZero];
    if (![reader startReading]) { [writer cancelWriting]; return Failure(Describe(reader.error)); }

    // Feed both tracks on this export worker. Respect encoder backpressure,
    // including while a long clip drains. Never enqueue a whole movie in memory.
    BOOL videoDone = NO, audioDone = !audio;
    double fraction = 0;
    NSUInteger frameCount = 0;
    NSString *problem;
    while (!videoDone || !audioDone) {
        @autoreleasepool {
            if (!progress(ctx,fraction)) { problem = FCText("Avbrutt","Cancelled"); break; }
            if (reader.status == AVAssetReaderStatusFailed || writer.status == AVAssetWriterStatusFailed) {
                problem = Describe(reader.error ?: writer.error);
                break;
            }
            BOOL advanced = NO;
            if (!videoDone && video.readyForMoreMediaData) {
                CMSampleBufferRef buffer = [frames copyNextSampleBuffer];
                if (buffer) {
                    fraction = CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(buffer))/CMTimeGetSeconds(scene.duration);
                    BOOL ok = [video appendSampleBuffer:buffer];
                    CFRelease(buffer);
                    if (!ok) { problem = Describe(writer.error); break; }
                    ++frameCount;
                } else {
                    videoDone = YES;
                    [video markAsFinished];
                }
                advanced = YES;
            }
            if (!audioDone && audio.readyForMoreMediaData) {
                CMSampleBufferRef buffer = [samples copyNextSampleBuffer];
                if (buffer) {
                    BOOL ok = [audio appendSampleBuffer:buffer];
                    CFRelease(buffer);
                    if (!ok) { problem = Describe(writer.error); break; }
                } else {
                    audioDone = YES;
                    [audio markAsFinished];
                }
                advanced = YES;
            }
            if (!advanced) [NSThread sleepForTimeInterval:0.002];
        }
    }
    if (problem || !frameCount || reader.status == AVAssetReaderStatusFailed) {
        NSString *message = problem ?: Describe(reader.error);
        if (reader.status == AVAssetReaderStatusReading) [reader cancelReading];
        if (writer.status == AVAssetWriterStatusWriting) [writer cancelWriting];
        return Failure(message);
    }
    [writer endSessionAtSourceTime:scene.duration];
    dispatch_semaphore_t done = dispatch_semaphore_create(0);
    [writer finishWritingWithCompletionHandler:^{ dispatch_semaphore_signal(done); }];
    dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
    if (writer.status != AVAssetWriterStatusCompleted) return Failure(Describe(writer.error));
    return Answer(@(frameCount));
}

char *fc_export(void *handle, const char *file, uint32_t mode, bool mov, double factor, uint32_t youtube, FCProgress progress, void *ctx) {
    @autoreleasepool { @try {
        return Export((__bridge FCScene *)handle, String(file), mode, mov, factor, youtube, progress, ctx);
    } @catch (NSException *ex) { return Failure(ex.reason); } }
}

// Non-Apple encoders consume frames straight from the same compositor. Keep
// one buffer locked while writing, respecting the stride of both YUV planes.
// No raw video intermediate and no intermediate lossy video encoding.
#import <unistd.h>
#import <errno.h>
static BOOL WriteBuffer(int fd, const uint8_t *data, size_t length) {
    while (length > 0) {
        ssize_t n = write(fd, data, length);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) return NO;
        data += n;
        length -= (size_t)n;
    }
    return YES;
}

static BOOL WriteFrame(int fd, CVPixelBufferRef frame, BOOL tenBit) {
    if (!frame || CVPixelBufferGetPlaneCount(frame) != 2) return NO;
    OSType expected = tenBit ? kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange : kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange;
    if (CVPixelBufferGetPixelFormatType(frame) != expected) return NO;
    if (CVPixelBufferLockBaseAddress(frame,kCVPixelBufferLock_ReadOnly) != kCVReturnSuccess) return NO;
    BOOL ok = YES;
    size_t width = CVPixelBufferGetWidth(frame)*(tenBit ? 2 : 1);
    for (size_t plane = 0; plane<2 && ok; ++plane) {
        size_t stride = CVPixelBufferGetBytesPerRowOfPlane(frame,plane);
        size_t height = CVPixelBufferGetHeightOfPlane(frame,plane);
        const uint8_t *base = CVPixelBufferGetBaseAddressOfPlane(frame,plane);
        if (!base || stride < width) ok = NO;
        else if (stride == width) ok = WriteBuffer(fd,base,height*stride);
        else for (size_t y=0; y<height && ok; ++y) ok = WriteBuffer(fd,base+y*stride,width);
    }
    CVPixelBufferUnlockBaseAddress(frame,kCVPixelBufferLock_ReadOnly);
    return ok;
}

static BOOL Silence(int fd, int64_t count) {
    static const uint8_t zeros[32768];
    while (count>0) {
        size_t frames = (size_t)MIN(count,8192);
        if (!WriteBuffer(fd,zeros,4*frames)) return NO;
        count -= frames;
    }
    return YES;
}

static BOOL WriteSamples(int fd, CMSampleBufferRef sample, int64_t *cursor, int64_t total) {
    CMBlockBufferRef block = CMSampleBufferGetDataBuffer(sample);
    if (!block) return NO;
    int64_t start=CMTimeConvertScale(CMSampleBufferGetPresentationTimeStamp(sample),48000,
        kCMTimeRoundingMethod_RoundHalfAwayFromZero).value;
    int64_t end = MIN(total, start+(int64_t)CMBlockBufferGetDataLength(block)/4);
    if (end <= *cursor || start >= total) return YES;
    if (start > *cursor && !Silence(fd,start-*cursor)) return NO;
    size_t offset=(size_t)MAX(0,*cursor-start)*4;
    size_t bytes=(size_t)(end-MAX(start,*cursor))*4;
    NSMutableData *data=[NSMutableData dataWithLength:bytes];
    if (CMBlockBufferCopyDataBytes(block,offset,bytes,data.mutableBytes)!=kCMBlockBufferNoErr) return NO;
    *cursor=end;
    return WriteBuffer(fd,data.bytes,bytes);
}

// Read source audio at the original rate, relative to the picture track
// for camera recordings or the audio track for a standalone song.
// The offline mixer can block indefinitely when draining a scaled track,
// even for an audio-only export. Preserve leading/trailing and internal gaps.
char *fc_source_pcm(const char *file, int fd, int64_t input, int64_t length,
                    FCProgress progress, void *ctx) {
    @autoreleasepool { @try {
        AVURLAsset *asset = Asset(String(file));
        AVAssetTrack *track = [asset tracksWithMediaType:AVMediaTypeAudio].firstObject;
        AVAssetTrack *picture = [asset tracksWithMediaType:AVMediaTypeVideo].firstObject;
        if (!track) return Failure(FCText("Lydspor mangler","Missing audio track"));
        CMTime start = CMTimeAdd((picture ?: track).timeRange.start,Time(input));
        int64_t cursor = CMTimeConvertScale(start,48000,kCMTimeRoundingMethod_RoundHalfAwayFromZero).value;
        int64_t total = cursor + length*48;
        CMTimeRange region = CMTimeRangeGetIntersection(track.timeRange,CMTimeRangeMake(start,Time(length)));
        if (CMTIMERANGE_IS_VALID(region) && !CMTIMERANGE_IS_EMPTY(region)) {
            NSError *error;
            AVAssetReader *reader = [[AVAssetReader alloc] initWithAsset:asset error:&error];
            if (!reader) return Failure(Describe(error));
            reader.timeRange = region;
            AVAssetReaderTrackOutput *out = [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:track
                outputSettings:AudioPCM()];
            if (![reader canAddOutput:out]) return Failure(FCText("Kan ikke lese lyden","Cannot read audio"));
            [reader addOutput:out];
            if (![reader startReading]) return Failure(Describe(reader.error));
            while (true) {
                @autoreleasepool {
                    CMSampleBufferRef sample=[out copyNextSampleBuffer];
                    if (!sample) break;
                    BOOL running=progress(ctx,0);
                    BOOL ok=running && WriteSamples(fd,sample,&cursor,total);
                    CFRelease(sample);
                    if (!ok) {
                        [reader cancelReading];
                        return Failure(running ? FCText("Kan ikke sende lyd","Cannot send audio") :
                            FCText("Avbrutt","Cancelled"));
                    }
                }
            }
            if (reader.status != AVAssetReaderStatusCompleted) return Failure(Describe(reader.error));
        }
        if (!Silence(fd,total-cursor)) return Failure(FCText("Kunne ikke skrive lyd","Could not write audio"));
        return Answer(@(length*48));
    } @catch (NSException *ex) { return Failure(ex.reason); } }
}

static char *Stream(FCScene *scene, int fd, BOOL audio, BOOL tenBit, CMTimeRange range, FCProgress progress, void *ctx) {
    if (audio && !scene.audio) return Answer(@0);
    NSError *error;
    AVAssetReader *reader = [[AVAssetReader alloc] initWithAsset:scene.asset error:&error];
    if (!reader) return Failure(Describe(error));
    reader.timeRange = range;
    AVAssetReaderOutput *output;
    if (audio) output=AudioReader(scene); else output=VideoReader(scene,tenBit);
    if (![reader canAddOutput:output]) return Failure(FCText("Ugyldig spor","Cannot read this track"));
    [reader addOutput:output];
    if (![reader startReading]) return Failure(Describe(reader.error));
    int64_t count=0, cursor=Millis(range.start)*48, total=Millis(CMTimeRangeGetEnd(range))*48;
    while (true) {
        @autoreleasepool {
            CMSampleBufferRef sample=[output copyNextSampleBuffer];
            if (!sample) break;
            double fraction=CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(sample))/CMTimeGetSeconds(scene.duration);
            BOOL running=!progress || progress(ctx,fraction);
            BOOL ok=running && (audio ? WriteSamples(fd,sample,&cursor,total) :
                WriteFrame(fd,CMSampleBufferGetImageBuffer(sample),tenBit));
            CFRelease(sample);
            if (!ok) {
                [reader cancelReading];
                return Failure(running ? FCText("Kunne ikke sende data til koderen","Cannot write to encoder") :
                    FCText("Avbrutt","Cancelled"));
            }
            ++count;
        }
    }
    if ((!count && progress) || reader.status != AVAssetReaderStatusCompleted) return Failure(Describe(reader.error));
    if (audio && !Silence(fd,total-cursor)) return Failure(FCText("Kunne ikke skrive lyd","Could not write audio"));
    return Answer(@(count));
}

char *fc_stream(void *handle, int fd, bool audio, bool tenBit, FCProgress progress, void *ctx) {
    @autoreleasepool { @try {
        FCScene *scene=(__bridge FCScene *)handle;
        return Stream(scene,fd,audio,tenBit,CMTimeRangeMake(kCMTimeZero,scene.duration),progress,ctx);
    } @catch (NSException *ex) { return Failure(ex.reason); } }
}

// Short, non-persistent audition. Reuse the same mix and sample placement
// as exported audio, but seek directly to the requested part of the edit.
char *fc_excerpt(void *handle, int fd, int64_t start, int64_t duration) {
    @autoreleasepool { @try {
        FCScene *scene=(__bridge FCScene *)handle;
        if (!scene.audio) {
            if (!Silence(fd,duration*48)) return Failure(FCText("Kunne ikke skrive lyd","Could not write audio"));
            return Answer(@0);
        }
        return Stream(scene,fd,YES,NO,CMTimeRangeMake(Time(start),Time(duration)),NULL,NULL);
    } @catch (NSException *ex) { return Failure(ex.reason); } }
}
