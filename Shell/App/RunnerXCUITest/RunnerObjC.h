#import <Foundation/Foundation.h>

// The little of the runner that Swift cannot do.

NS_ASSUME_NONNULL_BEGIN

/// Runs `work` and returns the exception it raised, if any. Swift cannot catch an Objective-C
/// exception: it ends the process, and with it the runner.
FOUNDATION_EXPORT NSException *_Nullable JarvisCatch(NS_NOESCAPE dispatch_block_t work);

/// Presses Shift with no other key and lets it go 0.05 s later, without waiting for it: iOS
/// takes it for use of the phone, and no app for anything (`KeepAwake`). Private classes of
/// XCTest, looked up by name. Returns what was missing, or `nil`.
FOUNDATION_EXPORT NSString *_Nullable JarvisPressShift(void);

NS_ASSUME_NONNULL_END
