#import "FC.h"

extern void fc_menu_window(NSWindow *window);

// Browse a song independently of the movie, even on an empty timeline.
// The catalogue worker owns the file and stops this player on dismissal.
char *fc_music_preview(const char *path, int64_t from, FCProgress report, void *ctx) {
    @autoreleasepool {
        NSError *error = nil;
        NSURL *url = [NSURL fileURLWithPath:String(path)];
        AVAudioPlayer *player = [[AVAudioPlayer alloc] initWithContentsOfURL:url error:&error];
        if (!player) return Failure(error.localizedDescription);
        player.volume = 0.5;
        player.currentTime = from / 1000.0;
        if (!report(ctx, player.currentTime / player.duration)) return Answer(@0);
        if (![player play]) return Failure(FCText("Kan ikke spille låten","Cannot play this song"));
        while (player.playing && report(ctx, player.currentTime / player.duration)) {
            [NSThread sleepForTimeInterval:0.025];
        }
        [player stop];
        return Answer(@0);
    }
}

// Playback gets its own hardware-backed layer. No decoded 4K frame crosses
// the Rust UI boundary. Mouse events go to the editor below the overlay.
@interface FCVideoView : NSView
@end
@implementation FCVideoView
- (NSView *)hitTest:(NSPoint)point { (void)point; return nil; }
@end

@interface FCPlayback : NSObject
@property (nonatomic) AVPlayer *player;
@property (atomic) BOOL seekingBack;
@property (nonatomic) FCVideoView *view;
@property (nonatomic) NSData *key;
@property (nonatomic) NSData *timeMap;
@property (nonatomic) NSString *failure;
@property (nonatomic) AVVideoComposition *latestVideo;
@end
@implementation FCPlayback
- (void)failed:(NSNotification *)notice {
    if (notice.object != self.player.currentItem) return;
    NSError *error = notice.userInfo[AVPlayerItemFailedToPlayToEndTimeErrorKey];
    self.failure = error.localizedDescription ?: FCText("Avspillingen stoppet","Playback stopped");
}
@end

void *fc_player(void *parent) {
    @autoreleasepool {
        NSView *host = (__bridge NSView *)parent;
        FCPlayback *p = [FCPlayback new];
        p.player = [AVPlayer playerWithPlayerItem:nil];
        p.player.automaticallyWaitsToMinimizeStalling = NO;
        p.player.actionAtItemEnd = AVPlayerActionAtItemEndPause;
        p.view = [[FCVideoView alloc] initWithFrame:NSZeroRect];
        AVPlayerLayer *layer = [AVPlayerLayer playerLayerWithPlayer:p.player];
        layer.videoGravity = AVLayerVideoGravityResizeAspect;
        p.view.layer = layer;
        p.view.wantsLayer = YES;
        p.view.hidden = YES;
        [host addSubview:p.view];
        fc_menu_window(host.window);
        host.window.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
        [[NSNotificationCenter defaultCenter] addObserver:p selector:@selector(failed:) name:AVPlayerItemFailedToPlayToEndTimeNotification object:nil];
        return (__bridge_retained void *)p;
    }
}

void fc_player_drop(void *handle) {
    @autoreleasepool {
        FCPlayback *p = CFBridgingRelease(handle);
        fc_scopes_enable(false);
        [[NSNotificationCenter defaultCenter] removeObserver:p];
        [p.player pause];
        [p.player replaceCurrentItemWithPlayerItem:nil];
        [p.view removeFromSuperview];
    }
}

void fc_place(void *handle,double x,double y,double w,double h,bool visible) {
    @autoreleasepool {
        FCPlayback *p = (__bridge FCPlayback *)handle;
        NSView *host = p.view.superview;
        if (!host.isFlipped) y = host.bounds.size.height-y-h;
        NSRect rect = NSMakeRect(x,y,w,h);
        if (!NSEqualRects(p.view.frame,rect) || p.view.hidden == visible) {
            [CATransaction begin];
            [CATransaction setDisableActions:YES];
            p.view.hidden = !visible;
            p.view.frame = rect;
            [CATransaction commit];
        }
    }
}

#ifdef FC_UI_TEST
#include <stdatomic.h>
static atomic_uint_fast64_t seekCount;
uint64_t fc_test_seeks(void) {return atomic_load(&seekCount);}
bool fc_test_has_scene(void *handle) {
    FCPlayback *p = (__bridge FCPlayback *)handle;
    return p.player.currentItem != nil;
}
#endif
int64_t fc_video_time(void *handle, int64_t at, bool toPicture) {
    FCPlayback *p=(__bridge FCPlayback *)handle;
    return MapBoundary(p.timeMap,at,toPicture);
}

void fc_seek(void *handle, int64_t at, bool exact) {
    @autoreleasepool {
        FCPlayback *p = (__bridge FCPlayback *)handle;
        CMTime delta = exact ? kCMTimeZero : Time(60);
        AVPlayerItem *item = p.player.currentItem;
        if (!item) return;
        CMTime time = PictureTime(MapBoundary(p.timeMap,at,YES),item.videoComposition.frameDuration,item.forwardPlaybackEndTime);
        [p.player seekToTime:time toleranceBefore:delta toleranceAfter:delta completionHandler:^(BOOL done) {
#ifdef FC_UI_TEST
            if (done) atomic_fetch_add(&seekCount,1);
#else
            (void)done;
#endif
        }];
    }
}

void fc_rate(void *handle, int rate) {
    @autoreleasepool {
        FCPlayback *p = (__bridge FCPlayback *)handle;
        p.player.rate = rate;
    }
}

void fc_rewind(void *handle, int64_t at) {
    @autoreleasepool {
        FCPlayback *p = (__bridge FCPlayback *)handle;
        if (p.seekingBack || !p.player.currentItem) return;
        p.seekingBack = YES;
        CMTime margin = Time(45);
        [p.player seekToTime:Time(MapBoundary(p.timeMap,at,YES)) toleranceBefore:margin toleranceAfter:margin completionHandler:^(BOOL done) {
            (void)done;
            p.seekingBack = NO;
        }];
    }
}

void fc_play(void *handle, bool play) {
    @autoreleasepool {
        FCPlayback *p = (__bridge FCPlayback *)handle;
        if (play) [p.player play];
        else {
            [p.player pause];
            // The item may already have buffered a frame with an older grade.
            if (p.latestVideo) {
                p.player.currentItem.videoComposition=p.latestVideo;
                p.latestVideo=nil;
            }
        }
    }
}

void fc_load(void *handle, void *input, int64_t at, bool play) {
    @autoreleasepool {
        FCPlayback *p = (__bridge FCPlayback *)handle;
        FCScene *scene = (__bridge FCScene *)input;
        p.failure = nil;
        p.latestVideo = nil;
        // Scope sampling runs slower than a continuous grade drag. Keep the
        // last frame for the worker while updating the same timeline.
        uint64_t preview=[p.key isEqualToData:scene.timelineKey] ? FCCurrentPreview() : FCNextPreview();
        for (FCInstruction *ins in scene.video.instructions) ins.previewID=preview;
        if (!scene) {
            [p.player pause];
            [p.player replaceCurrentItemWithPlayerItem:nil];
            p.key = nil;
            p.timeMap = nil;
            return;
        }
        @try {
            p.timeMap=scene.timeMap;
            if ([p.key isEqualToData:scene.timelineKey] && p.player.currentItem.status != AVPlayerItemStatusFailed) {
                AVVideoComposition *current = p.player.currentItem.videoComposition;
                if (play && p.player.rate>0 &&
                    CGSizeEqualToSize(scene.video.renderSize,current.renderSize) &&
                    CMTimeCompare(scene.video.frameDuration,current.frameDuration)==0 &&
                    current.instructions.count==scene.video.instructions.count) {
                    // A seek or a composition swap flushes the playback buffer.
                    // Keep it running for visual changes on the same edit.
                    NSArray *next=scene.video.instructions;
                    NSUInteger i=0;
                    for (FCInstruction *active in current.instructions) active.live=next[i++];
                    p.latestVideo=scene.video;
                    return;
                }
                // A paused AVPlayer re-renders its current frame when we assign
                // a fresh immutable composition. The asset and decoder survive.
                p.player.currentItem.videoComposition = scene.video;
            } else {
                AVPlayerItem *item = [AVPlayerItem playerItemWithAsset:scene.asset];
                item.videoComposition = scene.video;
                item.forwardPlaybackEndTime = scene.duration;
                item.audioMix = scene.audio;
                item.audioTimePitchAlgorithm = AVAudioTimePitchAlgorithmSpectral;
                [p.player replaceCurrentItemWithPlayerItem:item];
                p.key = scene.timelineKey;
            }
            fc_seek(handle,at,true);
            fc_play(handle,play);
        } @catch (NSException *ex) { p.failure = ex.reason; }
    }
}

int64_t fc_position(void *handle) {
    @autoreleasepool {
        FCPlayback *p = (__bridge FCPlayback *)handle;
        return MapBoundary(p.timeMap,Millis(p.player.currentTime),NO);
    }
}

char *fc_player_error(void *handle) {
    @autoreleasepool {
        FCPlayback *p = (__bridge FCPlayback *)handle;
        NSString *error = p.failure ?: p.player.currentItem.error.localizedDescription ?: p.player.error.localizedDescription;
        return error ? Answer(error) : NULL;
    }
}

char *fc_panel(const char *type, const char *name, const char *base, const char *extensions) {
    @autoreleasepool { @try {
        NSString *mode = String(type);
        BOOL save = [mode isEqual:@"save"] || [mode isEqual:@"export"];
        NSSavePanel *panel = save ? [NSSavePanel savePanel] : [NSOpenPanel openPanel];
        panel.canCreateDirectories = YES;
        panel.extensionHidden = NO;
        NSMutableArray *types = [NSMutableArray array];
        for (NSString *suffix in [String(extensions) componentsSeparatedByString:@","]) {
            UTType *type = [UTType typeWithFilenameExtension:suffix];
            if (type) [types addObject:type];
        }
        if (types.count) panel.allowedContentTypes = types;
        if (strlen(base)) panel.directoryURL = [NSURL fileURLWithPath:String(base) isDirectory:YES];
        if (save) {
            panel.nameFieldStringValue = String(name);
            panel.prompt = [mode isEqual:@"save"] ? FCText("Opprett","Create") : FCText("Eksporter","Export");
        } else {
            NSOpenPanel *open = (NSOpenPanel *)panel;
            open.allowsMultipleSelection = [mode isEqual:@"import"];
            open.canChooseDirectories = [mode isEqual:@"folder"];
            open.canChooseFiles = !open.canChooseDirectories;
            open.prompt = open.allowsMultipleSelection ? FCText("Importer","Import") : FCText("Velg","Select");
        }
        if ([panel runModal]!=NSModalResponseOK) return Answer(@[]);
        if (save) return Answer(@[panel.URL.path]);
        NSMutableArray *paths = [NSMutableArray array];
        for (NSURL *file in ((NSOpenPanel *)panel).URLs) [paths addObject:file.path];
        return Answer(paths);
    } @catch (NSException *ex) { return Failure(ex.reason); } }
}

void fc_reveal(const char *file) {
    @autoreleasepool {
        [[NSWorkspace sharedWorkspace] activateFileViewerSelectingURLs:@[[NSURL fileURLWithPath:String(file)]]];
    }
}

bool fc_ready(void *handle) {
    FCPlayback *p = (__bridge FCPlayback *)handle;
    return [(AVPlayerLayer *)p.view.layer isReadyForDisplay];
}

// Finder sends an open-documents Apple event rather than a command-line path.
// Install before DidFinishLaunching so a cold launch opens the chosen project.
@interface FCDocuments : NSObject
@property (nonatomic, copy) NSString *pending;
@end
static FCDocuments *documents;

@implementation FCDocuments
- (void)open:(NSAppleEventDescriptor *)event reply:(NSAppleEventDescriptor *)reply {
    (void)reply;
    NSAppleEventDescriptor *list = [event paramDescriptorForKeyword:keyDirectObject];
    NSURL *file = [list descriptorAtIndex:1].fileURLValue;
    if (file.isFileURL && [file.pathExtension.lowercaseString isEqualToString:@"fjord"])
        self.pending = file.path;
}
@end

void fc_watch_files(void) {
    @autoreleasepool {
        documents = [FCDocuments new];
        [[NSNotificationCenter defaultCenter] addObserverForName:NSApplicationWillFinishLaunchingNotification
            object:nil queue:nil usingBlock:^(NSNotification *note) {
                (void)note;
                [[NSAppleEventManager sharedAppleEventManager] setEventHandler:documents
                    andSelector:@selector(open:reply:) forEventClass:kCoreEventClass andEventID:kAEOpenDocuments];
            }];
    }
}

char *fc_pending_file(void) {
    @autoreleasepool {
        if (!documents.pending) return NULL;
        char *path = Answer(documents.pending);
        documents.pending = nil;
        return path;
    }
}
