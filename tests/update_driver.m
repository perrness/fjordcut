// Exercise callbacks that would otherwise require an interrupted install or an admin prompt.
#import "../native/updates.m"

@interface PendingUpdate : NSObject
@property (nonatomic) SPUUserUpdateStage stage;
@end

@implementation PendingUpdate
- (SPUAppcastSigningValidationStatus)signingValidationStatus {
    return SPUAppcastSigningValidationStatusSucceeded;
}
- (NSString *)displayVersionString { return @"2.0"; }
- (NSURL *)fileURL { return [NSURL URLWithString:@"https://example.org/other.zip"]; }
@end

int main(void) {
    @autoreleasepool {
        driver = [FCUpdateDriver new];
        driver.url = @"https://example.org/expected.zip";
        driver.version = @"2.0";
        PendingUpdate *update = [PendingUpdate new];
        update.stage = SPUUserUpdateStageInstalling;
        __block BOOL stopped = NO;
        [driver showUpdateFoundWithAppcastItem:(id)update state:(id)update
            reply:^(SPUUserUpdateChoice choice) {
                stopped = choice == SPUUserUpdateChoiceSkip;
            }];
        if (!stopped || ![driver.event isEqual:@"rejected"] || driver.ready) {
            NSLog(@"An unexpected pending install would survive application quit");
            return 1;
        }

        [driver showDownloadDidStartExtractingUpdate];
        [driver dismissUpdateInstallation];
        NSError *cancel = [NSError errorWithDomain:SUSparkleErrorDomain
            code:SUInstallationCanceledError userInfo:nil];
        [(id<SPUUpdaterDelegate>)driver updater:(id)[NSNull null]
            didFinishUpdateCycleForUpdateCheck:SPUUpdateCheckUpdates error:cancel];
        if (![driver.event isEqual:@"idle"]) return 2;
        puts("Pass: stopped mismatched pending install and recovered from cancelled authorization");
    }
    return 0;
}
