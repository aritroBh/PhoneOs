#import <Foundation/Foundation.h>

NS_ASSUME_NONNULL_BEGIN

/// Runs `work` and returns the exception it raised, if any. Swift cannot catch an Objective-C
/// exception: it ends the process, and with it the runner.
FOUNDATION_EXPORT NSException *_Nullable JarvisCatch(NS_NOESCAPE dispatch_block_t work);

NS_ASSUME_NONNULL_END
