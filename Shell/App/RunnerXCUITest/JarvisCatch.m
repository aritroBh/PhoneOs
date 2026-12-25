#import "JarvisCatch.h"

NSException *_Nullable JarvisCatch(NS_NOESCAPE dispatch_block_t work) {
    @try {
        work();
        return nil;
    } @catch (NSException *raised) {
        return raised;
    }
}
