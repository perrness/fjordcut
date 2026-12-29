#import "FC.h"

@implementation FCScene
@end

// Cache immutable AVURLAssets, invalidated when the referenced file changes.
static AVURLAsset *Source(NSMutableDictionary *loaded, NSString *path, NSError **error) {
    if (loaded[path]) return loaded[path];
    static NSCache *cache;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ cache = [NSCache new]; cache.countLimit = 256; });
    NSDictionary *attrs = [[NSFileManager defaultManager] attributesOfItemAtPath:path error:error];
    if (!attrs) return nil;
    NSArray *key = @[path, @(attrs.fileSystemNumber), @(attrs.fileSystemFileNumber),
                     attrs.fileModificationDate, @(attrs.fileSize)];
    AVURLAsset *asset = [cache objectForKey:key];
    if (!asset) {
        asset = Asset(path);
        [cache setObject:asset forKey:key];
    }
    loaded[path] = asset;
    return asset;
}

// All in/out points (including sound taken from video) are relative to
// the picture track. A standalone audio file uses its own start as zero.
static CMTimeRange SourceRange(AVAssetTrack *reference, NSDictionary *item) {
    CMTime start = CMTimeAdd(reference.timeRange.start,Time([item[@"in_ms"] longLongValue]));
    CMTime end = CMTimeAdd(reference.timeRange.start,Time([item[@"out_ms"] longLongValue]));
    return CMTimeRangeFromTimeToTime(start,end);
}

static CMTimeRange VideoSource(AVAssetTrack *video, NSDictionary *first, NSDictionary *last) {
    CMTimeRange range=VideoSpan([first[@"in_ms"] longLongValue], [last[@"out_ms"] longLongValue],
                                video.minFrameDuration);
    range.start=CMTimeAdd(video.timeRange.start,range.start);
    return CMTimeRangeGetIntersection(video.timeRange,range);
}

// A run of whole-frame edits can accumulate a fractional millisecond
// per clip. Keep its natural cadence until the edit actually requests a
// different frame count. Bound the correction to half an output frame.
static BOOL OnGrid(CMTime time, CMTime period) {
    CMTime t=CMTimeConvertScale(time,period.timescale,kCMTimeRoundingMethod_RoundTowardZero);
    return t.value % period.value == 0 && CMTimeCompare(time,t)==0;
}

// An edit can change color, zoom or fades without moving the source.
// Keep one source clock through those cuts. An internal boundary is an
// output time, not a second independently rounded source in-point.
static BOOL Continuous(NSDictionary *a, NSDictionary *b) {
    return [a[@"speed"] isEqual:b[@"speed"]] &&
           ([a[@"speed"] doubleValue]==1 || [a[@"retime_continues"] boolValue]) &&
           [a[@"out_ms"] isEqual:b[@"in_ms"]] && [a[@"path"] isEqual:b[@"path"]];
}

static CMTime VideoEnd(CMTime cursor, CMTimeRange source, CMTime step,
                       NSDictionary *clip, NSDictionary *next) {
    int64_t stop=[clip[@"at_ms"] longLongValue] + [clip[@"duration_ms"] longLongValue];
    CMTime requested=FrameTime(stop,step);
    if ([clip[@"speed"] doubleValue]!=1 || !CMTIMERANGE_IS_VALID(source) ||
        !OnGrid(cursor,step) || !OnGrid(source.duration,step)) return requested;
    CMTime natural=CMTimeConvertScale(CMTimeAdd(cursor,source.duration),step.timescale,kCMTimeRoundingMethod_RoundHalfAwayFromZero);
    double error=CMTimeGetSeconds(CMTimeSubtract(natural,Time(stop)));
    if (fabs(error)*2 >= CMTimeGetSeconds(step)) return requested;
    // Do not let a correction consume a short edit on either side.
    if (CMTimeCompare(natural, FrameTime([clip[@"at_ms"] longLongValue],step))<=0) return requested;
    if (next && CMTimeCompare(natural, FrameTime(stop+[next[@"duration_ms"] longLongValue],step))>=0) return requested;
    return natural;
}

static BOOL Insert(AVMutableCompositionTrack *dst, AVAssetTrack *src, CMTimeRange range,
                   CMTime at, CMTime duration, NSError **error) {
    if (!CMTIMERANGE_IS_VALID(range) || CMTIMERANGE_IS_EMPTY(range)) {
        *error = Problem(FCText("Kildetidene er utenfor filen. Kontroller inn- og utpunkt.","Source times are beyond the file. Check the in and out points."));
        return NO;
    }
    if (![dst insertTimeRange:range ofTrack:src atTime:at error:error]) return NO;
    if (CMTimeCompare(range.duration,duration) != 0) {
        [dst scaleTimeRange:CMTimeRangeMake(at,range.duration) toDuration:duration];
    }
    return YES;
}

static BOOL Mix(FCScene *scene, AVMutableComposition *composition, NSArray *sounds, NSMutableDictionary *loaded, NSError **error) {
    NSMutableArray<AVMutableCompositionTrack *> *lanes = [NSMutableArray array];
    NSMutableArray<AVMutableAudioMixInputParameters *> *params = [NSMutableArray array];
    NSMutableArray<NSValue *> *ends = [NSMutableArray array];
    for (NSDictionary *item in sounds) {
        AVURLAsset *asset = Source(loaded,item[@"path"],error);
        if (!asset) return NO;
        AVAssetTrack *track = [asset tracksWithMediaType:AVMediaTypeAudio].firstObject;
        if (!track) { *error = Problem(FCText("Det valgte lydsporet finnes ikke i filen","The chosen audio track is missing")); return NO; }
        CMTime at = Time([item[@"at_ms"] longLongValue]);
        CMTime duration = Time([item[@"duration_ms"] longLongValue]);
        AVAssetTrack *reference = [asset tracksWithMediaType:AVMediaTypeVideo].firstObject ?: track;
        CMTimeRange requested = SourceRange(reference,item);
        CMTimeRange overlap = CMTimeRangeGetIntersection(track.timeRange,requested);
        if (!CMTIMERANGE_IS_VALID(overlap) || CMTIMERANGE_IS_EMPTY(overlap)) continue;

        // Scale the audible part by the same ratio as the requested video
        // edit. Keep silence on either side and fades on the full edit.
        int32_t sourceMs = (int32_t)Millis(requested.duration);
        int32_t editMs = (int32_t)Millis(duration);
        CMTime offset = CMTimeSubtract(overlap.start,requested.start);
        CMTime audioAt = CMTimeAdd(at, CMTimeMultiplyByRatio(offset,editMs,sourceMs));
        CMTime audioDuration = CMTimeMultiplyByRatio(overlap.duration,editMs,sourceMs);
        if (CMTimeCompare(audioDuration,kCMTimeZero) <= 0) continue;
        // An offline audition can prepare just part of a retimed take.
        // Its fades and lane occupancy stay on the original edit clock.
        if (item[@"render_offset_ms"]) {
            audioAt=CMTimeAdd(at,Time([item[@"render_offset_ms"] longLongValue]));
            audioDuration=overlap.duration;
        }
        NSUInteger lane = 0;
        while (lane < lanes.count && CMTimeCompare(ends[lane].CMTimeValue,at)>0) lane++;
        if (lane == lanes.count) {
            AVMutableCompositionTrack *t = [composition addMutableTrackWithMediaType:AVMediaTypeAudio preferredTrackID:2+(int32_t)lane];
            if (!t) { *error=Problem(FCText("For mange samtidige lydspor","Too many overlapping audio tracks")); return NO; }
            [lanes addObject:t];
            [ends addObject:[NSValue valueWithCMTime:kCMTimeZero]];
            [params addObject:[AVMutableAudioMixInputParameters audioMixInputParametersWithTrack:t]];
        }
        if (!Insert(lanes[lane],track,overlap,audioAt,audioDuration,error)) return NO;
        ends[lane] = [NSValue valueWithCMTime:CMTimeAdd(at,duration)];
        AVMutableAudioMixInputParameters *p = params[lane];
        float gain = [item[@"volume"] floatValue];
        CMTime fadeIn = Time([item[@"fade_in_ms"] longLongValue]);
        CMTime fadeOut = Time([item[@"fade_out_ms"] longLongValue]);
        if (fadeIn.value) {
            [p setVolumeRampFromStartVolume:0 toEndVolume:gain timeRange:CMTimeRangeMake(at,fadeIn)];
        } else {
            [p setVolume:gain atTime:at];
        }
        if (fadeOut.value) {
            CMTime fadeAt = CMTimeAdd(at, CMTimeSubtract(duration,fadeOut));
            [p setVolumeRampFromStartVolume:gain toEndVolume:0 timeRange:CMTimeRangeMake(fadeAt,fadeOut)];
        }
    }
    if (params.count) {
        AVMutableAudioMix *mix = [AVMutableAudioMix audioMix];
        mix.inputParameters = params;
        scene.audio = mix;
    }
    return YES;
}

// Additional video tracks share a lane when their times do not overlap.
// Layer order stays in the project order, independently of decoder lanes.
// Editing and audio keep their original millisecond positions. Resolve both
// edges of a visual layer on the very same picture clock as the base cut.
// Use these copies for AVFoundation placement, live style and compositing.
static NSArray *PictureLayers(NSArray *items, NSData *changes) {
    if (!changes.length || !items.count) return items;
    NSMutableArray *layers=[NSMutableArray arrayWithCapacity:items.count];
    for (NSDictionary *item in items) {
        int64_t at=[item[@"at_ms"] longLongValue];
        int64_t stop=at+[item[@"duration_ms"] longLongValue];
        int64_t begin=MapBoundary(changes,at,YES);
        int64_t end=MapBoundary(changes,stop,YES);
        if (end<=begin) continue;
        if (begin==at && end==stop) {
            [layers addObject:item];
            continue;
        }
        NSMutableDictionary *copy=item.mutableCopy;
        copy[@"at_ms"]=@(begin);
        copy[@"duration_ms"]=@(end-begin);
        [layers addObject:copy];
    }
    return layers;
}

static BOOL AddVideos(CMTime period, FCScene *scene, AVMutableComposition *composition, NSArray *items,
                      NSMutableDictionary *loaded, NSMutableArray *timeline, NSError **error) {
    NSMutableArray<AVMutableCompositionTrack *> *lanes = [NSMutableArray array];
    NSMutableArray<NSValue *> *ends = [NSMutableArray array];
    NSMutableDictionary *sources = [NSMutableDictionary dictionary];
    NSMutableArray *videos = [NSMutableArray array];
    for (NSDictionary *item in items) if ([item[@"video"] boolValue]) [videos addObject:item];
    [videos sortUsingComparator:^NSComparisonResult(NSDictionary *a, NSDictionary *b) {
        NSComparisonResult when = [a[@"at_ms"] compare:b[@"at_ms"]];
        return when == NSOrderedSame ? [a[@"id"] compare:b[@"id"]] : when;
    }];
    for (NSDictionary *item in videos) {
        AVURLAsset *asset = Source(loaded,item[@"path"],error);
        if (!asset) return NO;
        AVAssetTrack *video = [asset tracksWithMediaType:AVMediaTypeVideo].firstObject;
        if (!video) { *error=Problem(FCText("Videolaget mangler video","Missing layer video")); return NO; }
        int64_t start=[item[@"at_ms"] longLongValue];
        CMTimeRange placement=VideoSpan(start,start+[item[@"duration_ms"] longLongValue],period);
        CMTime at=placement.start, duration=placement.duration;
        NSUInteger lane=0;
        while (lane<lanes.count && CMTimeCompare(at,ends[lane].CMTimeValue)<0) lane++;
        if (lane==lanes.count) {
            AVMutableCompositionTrack *t = [composition addMutableTrackWithMediaType:AVMediaTypeVideo
                preferredTrackID:kCMPersistentTrackID_Invalid];
            if (!t) { *error=Problem(FCText("For mange samtidige videolag","Too many video layers")); return NO; }
            [lanes addObject:t];
            [ends addObject:[NSValue valueWithCMTime:kCMTimeZero]];
        }
        AVMutableCompositionTrack *track=lanes[lane];
        CMTimeRange range=VideoSource(video,item,item);
        if (!Insert(track,video,range,at,duration,error)) return NO;
        ends[lane]=[NSValue valueWithCMTime:CMTimeAdd(at,duration)];
        CGAffineTransform transform=video.preferredTransform;
        sources[item[@"id"]]=@{@"track":@(track.trackID),
            @"transform":[NSValue valueWithBytes:&transform objCType:@encode(CGAffineTransform)]};
        [timeline addObject:@[@(track.trackID),item[@"path"],item[@"at_ms"],item[@"in_ms"],item[@"out_ms"]]];
    }
    scene.videoLayers=sources;
    return YES;
}

static NSArray *LoadOverlays(NSArray *items, FCScene *scene, NSArray *tables, NSError **error) {
    NSMutableArray *overlays = [NSMutableArray array];
    for (NSDictionary *o in items) {
        NSMutableDictionary *item = o.mutableCopy;
        if ([o[@"video"] boolValue]) {
            NSDictionary *source=scene.videoLayers[o[@"id"]];
            if (!source) { *error=Problem(FCText("Ukjent videolag","Missing video layer")); return nil; }
            [item addEntriesFromDictionary:source];
            if (o[@"cube"]) {
                NSData *data=tables[[o[@"cube"] unsignedIntegerValue]];
                item[@"data"]=data;
                item[@"dimension"]=@(llround(cbrt((double)data.length/(4*sizeof(float)))));
            }
        } else if (![o[@"subtitle"] boolValue]) {
            // Subtitle bitmaps are loaded on demand. Keeping one for every
            // sentence in a long movie would defeat the bounded graphic cache.
            FCGraphic *graphic = [FCGraphic load:o size:scene.size error:error];
            if (!graphic) return nil;
            item[@"graphic"] = graphic;
        }
        [overlays addObject:item];
    }
    return overlays;
}

static NSArray *Active(NSArray *overlays,CMTimeRange interval) {
    int64_t at=Millis(interval.start), end=Millis(CMTimeRangeGetEnd(interval));
    NSMutableArray *active = [NSMutableArray array];
    for (NSDictionary *o in overlays) {
        int64_t begin = [o[@"at_ms"] longLongValue];
        if (begin < end && begin+[o[@"duration_ms"] longLongValue] > at)
            [active addObject:o];
    }
    return active;
}

// AVFoundation needs the exact source IDs for each interval. Split only
// the decoding instructions at layer boundaries, keeping the full clip
// range for fades and the original index for live regrading.
static NSArray *Instructions(NSArray *base, NSArray *overlays, CMTime period, CMTime assetDuration) {
    NSMutableArray *output=[NSMutableArray array];
    for (FCInstruction *main in base) {
        int64_t at=Millis(main.timeRange.start);
        int64_t end=Millis(CMTimeRangeGetEnd(main.timeRange));
        NSArray *active=Active(overlays,main.timeRange);
        NSMutableSet<NSNumber *> *points=nil;
        for (NSDictionary *o in active) {
            if (!o[@"track"]) continue;
            int64_t t=[o[@"at_ms"] longLongValue], stop=t+[o[@"duration_ms"] longLongValue];
            if (!points) points=[NSMutableSet setWithObject:@(end)];
            if (t>at && t<end) [points addObject:@(t)];
            if (stop>at && stop<end) [points addObject:@(stop)];
        }
        if (!points) {
            main.overlays=active;
            [output addObject:main];
            continue;
        }
        for (NSNumber *bound in [points.allObjects sortedArrayUsingSelector:@selector(compare:)]) {
            FCInstruction *ins=[FCInstruction new];
            ins.track=main.track;
            ins.transform=main.transform;
            ins.clipIndex=main.clipIndex;
            ins.mainRange=main.mainRange;
            ins.clip=main.clip;
            ins.cube=main.cube;
            ins.cubeSize=main.cubeSize;
            ins.timeRange=VideoSpan(at,bound.longLongValue,period);
            ins.overlays=Active(active,ins.timeRange);
            NSMutableArray *tracks=[NSMutableArray arrayWithObject:@(main.track)];
            for (NSDictionary *o in ins.overlays) if (o[@"track"]) [tracks addObject:o[@"track"]];
            ins.sources=tracks;
            [output addObject:ins];
            at=bound.longLongValue;
        }
    }
    // Millisecond audio can outlast the exact picture end by a fraction
    // of a frame. AVPlayer checks coverage of the whole asset even with
    // forwardPlaybackEndTime set, and silently skips video if there's a gap.
    // Extend only the final instruction, leaving fades and movie length intact.
    FCInstruction *last=output.lastObject;
    if (last && CMTimeCompare(CMTimeRangeGetEnd(last.timeRange),assetDuration)<0)
        last.timeRange=CMTimeRangeFromTimeToTime(last.timeRange.start,assetDuration);
    return output;
}

static void Apply(FCInstruction *ins,NSDictionary *clip,NSArray *tables) {
    ins.clip=clip;
    if (clip[@"cube"]) {
        NSData *cube=tables[[clip[@"cube"] unsignedIntegerValue]];
        ins.cube=cube;
        ins.cubeSize=(uint32_t)llround(cbrt((double)cube.length / (4*sizeof(float))));
    }
}

static FCScene *Restyle(FCScene *old, NSDictionary *plan, NSArray *tables, NSError **error) {
    FCScene *scene=[FCScene new];
    scene.size=old.size;
    scene.duration=old.duration;
    scene.timeMap=old.timeMap;
    scene.fps=old.fps;
    scene.asset=old.asset;
    scene.audio=old.audio;
    scene.timelineKey=old.timelineKey;
    scene.videoLayers=old.videoLayers;
    NSArray *overlays=nil;
    if (plan[@"overlays"]) {
        overlays=LoadOverlays(PictureLayers(plan[@"overlays"],scene.timeMap),scene,tables,error);
        if (!overlays) return nil;
    }
    // New instruction objects isolate playback overrides from the base
    // scene while sharing source assets, geometry and unchanged LUT bytes.
    AVMutableVideoComposition *video=[old.video mutableCopy];
    NSMutableArray *updated=[NSMutableArray arrayWithCapacity:old.video.instructions.count];
    for (FCInstruction *prior in old.video.instructions) {
        FCInstruction *ins=[FCInstruction new];
        ins.track=prior.track;
        ins.timeRange=prior.timeRange;
        ins.mainRange=prior.mainRange;
        ins.clipIndex=prior.clipIndex;
        ins.sources=prior.sources;
        ins.transform=prior.transform;
        ins.overlays=overlays ? Active(overlays,prior.timeRange) : prior.overlays;
        NSDictionary *clip=plan[@"changes"][@(prior.clipIndex).stringValue];
        if (clip) Apply(ins,clip,tables);
        else {
            ins.clip=prior.clip;
            ins.cube=prior.cube;
            ins.cubeSize=prior.cubeSize;
        }
        [updated addObject:ins];
    }
    video.instructions=updated;
    scene.video=video;
    return scene;
}

static FCScene *Build(NSDictionary *plan, NSArray *tables, NSError **error) {
    FCScene *scene = [FCScene new];
    if ([plan[@"speech"] boolValue]) {
        // Preserve the mixer's timeline clock without opening muted picture
        // sources or other recordings outside the requested audio window.
        AVMutableComposition *audio = [AVMutableComposition composition];
        if (!Mix(scene,audio,plan[@"audio"],[NSMutableDictionary dictionary],error)) return nil;
        scene.asset = audio;
        scene.duration = Time([plan[@"duration_ms"] longLongValue]);
        return scene;
    }
    scene.size = CGSizeMake([plan[@"width"] doubleValue],[plan[@"height"] doubleValue]);
    CMTime period = CMTimeMake([plan[@"fps_den"] intValue], [plan[@"fps_num"] intValue]);
    scene.fps = 1.0 / CMTimeGetSeconds(period);
    if (![plan[@"duration_ms"] longLongValue]) { *error = Problem(FCText("Legg en video på tidslinjen først","Add a video to the timeline first")); return nil; }

    // Video and camera audio share one immutable asset and metadata lookup
    // per path, even with repeated shots or a library larger than the cache.
    NSMutableDictionary *loaded = [NSMutableDictionary dictionary];
    AVMutableComposition *composition = [AVMutableComposition composition];
    AVMutableCompositionTrack *main = [composition addMutableTrackWithMediaType:AVMediaTypeVideo preferredTrackID:1];
    NSMutableArray *instructions = [NSMutableArray array], *timeline = [NSMutableArray array];
    [timeline addObject:@[plan[@"fps_num"],plan[@"fps_den"]]];
    // A new file at the same URL must also replace the AVPlayerItem.
    if (plan[@"originals"]) [timeline addObject:plan[@"originals"]];
    CMTime cursor=kCMTimeZero;
    NSMutableData *changes=nil;
    NSArray *clips=plan[@"clips"];
    for (NSUInteger idx=0; idx<clips.count;) {
        NSUInteger last=idx;
        while (last+1<clips.count && Continuous(clips[last],clips[last+1])) ++last;
        NSDictionary *first=clips[idx], *next=last+1<clips.count ? clips[last+1] : nil;
        AVURLAsset *asset = Source(loaded,first[@"path"],error);
        if (!asset) return nil;
        AVAssetTrack *video = [asset tracksWithMediaType:AVMediaTypeVideo].firstObject;
        if (!video) { *error = Problem(FCText("Kilden har ingen video","The source has no video")); return nil; }
        CMTimeRange range = VideoSource(video,first,clips[last]);
        CMTime end=VideoEnd(cursor,range,period,clips[last],next);
        if (!Insert(main,video,range,cursor,CMTimeSubtract(end,cursor),error)) return nil;
        for (; idx<=last; ++idx) {
            NSDictionary *clip=clips[idx];
            int64_t stop=[clip[@"at_ms"] longLongValue]+[clip[@"duration_ms"] longLongValue];
            CMTime at=cursor;
            cursor=idx==last ? end : FrameTime(stop,period);
            FCVideoBoundary cut={ stop, Millis(cursor) };
            if (cut.picture!=cut.edit) {
                if (!changes) changes=[NSMutableData data];
                [changes appendBytes:&cut length:sizeof(cut)];
            }
            [timeline addObject:@[clip[@"path"],clip[@"in_ms"],clip[@"out_ms"],clip[@"duration_ms"],clip[@"speed"]]];
            FCInstruction *ins = [FCInstruction new];
            ins.track = main.trackID;
            ins.timeRange = CMTimeRangeFromTimeToTime(at,cursor);
            ins.transform = video.preferredTransform;
            Apply(ins,clip,tables);
            ins.mainRange=ins.timeRange;
            ins.clipIndex=idx;
            [instructions addObject:ins];
        }
    }
    scene.duration=cursor;
    scene.timeMap=changes.copy;
    if (!Mix(scene,composition,plan[@"audio"],loaded,error)) return nil;
    [timeline addObject:plan[@"audio"]];
    NSArray *layers=PictureLayers(plan[@"overlays"],scene.timeMap);
    if (!AddVideos(period,scene,composition,layers,loaded,timeline,error)) return nil;
    NSArray *overlays=LoadOverlays(layers,scene,tables,error);
    if (!overlays) return nil;
    scene.timelineKey = [NSJSONSerialization dataWithJSONObject:timeline options:NSJSONWritingSortedKeys error:nil];
    scene.asset = composition;
    AVMutableVideoComposition *vc = [AVMutableVideoComposition videoComposition];
    vc.customVideoCompositorClass = FCCompositor.class;
    vc.instructions = Instructions(instructions,overlays,period,composition.duration);
    vc.renderSize = scene.size;
    vc.frameDuration = period;
    vc.colorPrimaries = AVVideoColorPrimaries_ITU_R_709_2;
    vc.colorTransferFunction = AVVideoTransferFunction_ITU_R_709_2;
    vc.colorYCbCrMatrix = AVVideoYCbCrMatrix_ITU_R_709_2;
    scene.video = vc;
    return scene;
}

void *fc_scene(void *previous, const char *json, const FCTable *tables, size_t count, char **message) {
    @autoreleasepool { @try {
        NSError *error;
        NSDictionary *plan = [NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:json length:strlen(json)] options:0 error:&error];
        if (!plan) { *message = Failure(error.localizedDescription); return NULL; }
        NSMutableArray *cubes = [NSMutableArray array];
        for (size_t i=0; i<count; i++) {
            size_t n = tables[i].size;
            [cubes addObject:[NSData dataWithBytes:tables[i].data length:n*n*n*sizeof(float)*4]];
        }
        FCScene *scene = previous ? Restyle((__bridge FCScene *)previous,plan,cubes,&error) : Build(plan,cubes,&error);
        if (!scene) { *message = Failure(error.localizedDescription); return NULL; }
        return (__bridge_retained void *)scene;
    } @catch (NSException *ex) { *message = Failure(ex.reason); return NULL; } }
}

void fc_scene_retain(void *scene) { CFRetain(scene); }

void fc_scene_drop(void *scene) {
    @autoreleasepool { CFBridgingRelease(scene); }
}

char *fc_frame(void *handle, int64_t at) {
    @autoreleasepool { @try {
        FCScene *scene = (__bridge FCScene *)handle;
        AVAssetImageGenerator *gen = [AVAssetImageGenerator assetImageGeneratorWithAsset:scene.asset];
        gen.videoComposition = scene.video;
        gen.requestedTimeToleranceBefore = scene.video.frameDuration;
        gen.requestedTimeToleranceAfter = kCMTimeZero;
        NSError *error;
        CGImageRef image = [gen copyCGImageAtTime:PictureTime(MapBoundary(scene.timeMap,at,YES),scene.video.frameDuration,scene.duration) actualTime:nil error:&error];
        if (!image) return Failure(error.localizedDescription);
        NSString *s = JPEG(image);
        CGImageRelease(image);
        return s ? Answer(s) : Failure(FCText("Kunne ikke lage bilde","Failed to render image"));
    } @catch (NSException *ex) { return Failure(ex.reason); } }
}
