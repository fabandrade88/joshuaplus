// What the iPhone app has to tell the system and Rust cannot do without
// `unsafe`: how its sound behaves and which files stay out of iCloud Backup.
// Compiled into the Xcode project (see docs/mobile.md); nothing calls it, it
// registers itself when the app is loaded.
#import <AVFoundation/AVFoundation.h>
#import <UIKit/UIKit.h>

@interface JoshuaPhone : NSObject
@end

@implementation JoshuaPhone

+ (void)load {
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    [center addObserver:self
               selector:@selector(launched)
                   name:UIApplicationDidFinishLaunchingNotification
                 object:nil];
    [center addObserver:self
               selector:@selector(keepStemsOutOfBackup)
                   name:UIApplicationDidEnterBackgroundNotification
                 object:nil];
}

+ (void)launched {
    // Playing along is the point of the app, so it is heard with the Silent
    // switch on. The session starts with the first song, not here: opening
    // Joshua+ does not stop the music of another app.
    NSError *error = nil;
    if (![AVAudioSession.sharedInstance setCategory:AVAudioSessionCategoryPlayback error:&error]) {
        NSLog(@"Joshua+: audio session: %@", error.localizedDescription);
    }
    [self keepStemsOutOfBackup];
}

// The stems and the separation engine are large and the app can make or
// download them again. The imported songs and the recordings are backed up:
// the user may have no other copy.
+ (void)keepStemsOutOfBackup {
    NSFileManager *files = NSFileManager.defaultManager;
    NSURL *documents = [files URLsForDirectory:NSDocumentDirectory inDomains:NSUserDomainMask].firstObject;
    NSURL *songs = [documents URLByAppendingPathComponent:@"songs" isDirectory:YES];
    for (NSURL *song in [files contentsOfDirectoryAtURL:songs
                             includingPropertiesForKeys:nil
                                                options:NSDirectoryEnumerationSkipsHiddenFiles
                                                  error:nil]) {
        [self exclude:[song URLByAppendingPathComponent:@"stems" isDirectory:YES]];
    }
    NSURL *support = [files URLsForDirectory:NSApplicationSupportDirectory inDomains:NSUserDomainMask].firstObject;
    NSString *identifier = NSBundle.mainBundle.bundleIdentifier;
    if (identifier) {
        NSURL *own = [support URLByAppendingPathComponent:identifier isDirectory:YES];
        [self exclude:[own URLByAppendingPathComponent:@"models" isDirectory:YES]];
    }
}

+ (void)exclude:(NSURL *)directory {
    if ([directory checkResourceIsReachableAndReturnError:nil]) {
        [directory setResourceValue:@YES forKey:NSURLIsExcludedFromBackupKey error:nil];
    }
}

@end
