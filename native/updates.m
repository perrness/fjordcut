#import "FC.h"

// All user-driver callbacks and all calls from the editor run on the main thread.
// Sparkle owns the transfer, archive validation, installer and relaunch.
#ifdef FC_SPARKLE
#import <Sparkle/Sparkle.h>

@interface FCUpdateDriver : NSObject <SPUUserDriver, SPUUpdaterDelegate>
@property(nonatomic, copy) NSString *version;
@property(nonatomic, copy) NSString *url;
@property(nonatomic, copy) void (^cancel)(void);
@property(nonatomic, copy) void (^ready)(SPUUserUpdateChoice);
@property(nonatomic) uint64_t total;
@property(nonatomic) uint64_t received;
// The editor only needs the latest progress, not one event per network packet.
@property(nonatomic, strong) id event;
@end

@implementation FCUpdateDriver
- (void)showUpdatePermissionRequest:(SPUUpdatePermissionRequest *)request
                              reply:(void (^)(SUUpdatePermissionResponse *))reply {
    // Fjordcut schedules its own checks and stores the user's preference.
    reply([[SUUpdatePermissionResponse alloc] initWithAutomaticUpdateChecks:NO sendSystemProfile:NO]);
}
- (void)showUserInitiatedUpdateCheckWithCancellation:(void (^)(void))cancel {
    self.cancel = cancel;
}
- (void)showUpdateFoundWithAppcastItem:(SUAppcastItem *)item state:(SPUUserUpdateState *)state
                                reply:(void (^)(SPUUserUpdateChoice))reply {
    self.cancel = nil;
    // Sparkle may still present items from a failed feed in a restricted mode.
    // Require a signed feed and exactly the update the user clicked on.
    if (item.signingValidationStatus != SPUAppcastSigningValidationStatusSucceeded ||
        ![item.displayVersionString isEqual:self.version] ||
        ![item.fileURL.absoluteString isEqual:self.url] || item.informationOnlyUpdate) {
        self.event = @"rejected";
        // Dismiss would leave a resumed installation queued for application quit.
        reply(state.stage == SPUUserUpdateStageInstalling
              ? SPUUserUpdateChoiceSkip : SPUUserUpdateChoiceDismiss);
    } else if (state.stage == SPUUserUpdateStageInstalling) {
        [self showReadyToInstallAndRelaunch:reply];
    } else {
        reply(SPUUserUpdateChoiceInstall);
    }
}
- (void)showUpdateReleaseNotesWithDownloadData:(SPUDownloadData *)data {}
- (void)showUpdateReleaseNotesFailedToDownloadWithError:(NSError *)error {}
- (void)showUpdateNotFoundWithError:(NSError *)error acknowledgement:(void (^)(void))ack {
    [self showUpdaterError:error acknowledgement:ack];
}
- (void)showUpdaterError:(NSError *)error acknowledgement:(void (^)(void))ack {
    self.event = @{@"failed":error.localizedDescription};
    ack();
}
- (void)showDownloadInitiatedWithCancellation:(void (^)(void))cancel {
    self.received = 0;
    self.total = 0;
    self.cancel = cancel;
    self.event = @{@"downloading":@0};
}
- (void)showDownloadDidReceiveExpectedContentLength:(uint64_t)length {
    self.total = length;
}
- (void)showDownloadDidReceiveDataOfLength:(uint64_t)length {
    self.received += length;
    if (self.total) self.event = @{@"downloading":@(MIN(100, (int)(100.0*self.received/self.total)))};
}
- (void)showDownloadDidStartExtractingUpdate {
    self.cancel = nil;
    self.event = @"preparing";
}
- (void)showExtractionReceivedProgress:(double)progress {}
- (void)showReadyToInstallAndRelaunch:(void (^)(SPUUserUpdateChoice))reply {
    self.cancel = nil;
    self.ready = reply;
    self.event = @"ready";
}
- (void)showInstallingUpdateWithApplicationTerminated:(BOOL)terminated
                         retryTerminatingApplication:(void (^)(void))retry {
    self.event = @"installing";
}
- (void)showUpdateInstalledAndRelaunched:(BOOL)relaunched acknowledgement:(void (^)(void))ack {
    ack();
}
- (void)dismissUpdateInstallation {
    self.cancel = nil;
    self.ready = nil;
}
- (void)updater:(SPUUpdater *)updater didFinishUpdateCycleForUpdateCheck:(SPUUpdateCheck)check
          error:(NSError *)error {
    // Dismissing macOS authorization can finish the cycle without an error panel.
    if ([error.domain isEqual:SUSparkleErrorDomain] && error.code == SUInstallationCanceledError) {
        self.event = @"idle";
    }
}
@end

static FCUpdateDriver *driver;
static SPUUpdater *updater;

bool fc_update_begin(const char *version, const char *url) {
    @autoreleasepool {
        if (!updater) {
            NSBundle *app = NSBundle.mainBundle;
            if (![app objectForInfoDictionaryKey:@"SUPublicEDKey"]) return false;
            driver = [FCUpdateDriver new];
            SPUUpdater *candidate = [[SPUUpdater alloc] initWithHostBundle:app
                applicationBundle:app userDriver:driver delegate:driver];
            NSError *error = nil;
            if (![candidate startUpdater:&error]) {
                driver.event = @{@"failed":error.localizedDescription ?: @""};
                return true;
            }
            updater = candidate;
        }
        if (!updater.canCheckForUpdates || updater.sessionInProgress) return false;
        driver.version = String(version);
        driver.url = String(url);
        driver.event = nil;
        [updater checkForUpdates];
        return true;
    }
}

char *fc_update_event(void) {
    @autoreleasepool {
        if (!driver.event) return NULL;
        char *result = Answer(driver.event);
        driver.event = nil;
        return result;
    }
}

bool fc_update_cancel(void) {
    @autoreleasepool {
        void (^cancel)(void) = driver.cancel;
        if (!cancel) return false;
        driver.cancel = nil;
        cancel();
        return true;
    }
}

bool fc_update_install(void) {
    @autoreleasepool {
        void (^reply)(SPUUserUpdateChoice) = driver.ready;
        if (!reply) return false;
        driver.ready = nil;
        reply(SPUUserUpdateChoiceInstall);
        return true;
    }
}
#else
// A standalone Cargo binary has no .app to replace.
bool fc_update_begin(const char *version, const char *url) {
    (void)version;
    (void)url;
    return false;
}
char *fc_update_event(void) { return NULL; }
bool fc_update_cancel(void) { return false; }
bool fc_update_install(void) { return false; }
#endif
