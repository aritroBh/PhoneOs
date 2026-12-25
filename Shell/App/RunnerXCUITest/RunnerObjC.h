#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>

// The little of the runner that Swift cannot do.

NS_ASSUME_NONNULL_BEGIN

/// Runs `work` and returns the exception it raised, if any. Swift cannot catch an Objective-C
/// exception: it ends the process, and with it the runner.
FOUNDATION_EXPORT NSException *_Nullable JarvisCatch(NS_NOESCAPE dispatch_block_t work);

/// What became of an event the runner made itself.
typedef NS_ENUM(NSInteger, JarvisEvent) {
    JarvisEventDone,
    /// XCTest has no such event: nothing went to the phone.
    JarvisEventNotSent,
    /// It went out, and a problem was reported.
    JarvisEventFailed,
};

/// Moves one finger over the upright screen: it touches at the first position and leaves right
/// after the last. `positions`: x, y and the seconds since the touch, for each of `count`.
/// Returns when it is over. Private classes of XCTest, looked up by name. `why`: what was
/// missing or went wrong, never with words of the screen.
FOUNDATION_EXPORT JarvisEvent JarvisMoveFinger(const double *positions, NSInteger count, NSString *_Nullable *_Nullable why);

/// The element at a point of the upright screen, asked of iOS's test service itself; `nil` when
/// it does not tell within `seconds`. For an XCTest whose own method for it raises (Xcode 26.6).
FOUNDATION_EXPORT id _Nullable JarvisElementAtPoint(CGPoint point, double seconds, NSString *_Nullable *_Nullable why);

/// Presses Shift with no other key and lets it go 0.05 s later, without waiting for it: iOS
/// takes it for use of the phone, and no app for anything (`KeepAwake`). Private classes of
/// XCTest, looked up by name. Returns what was missing, or `nil`.
FOUNDATION_EXPORT NSString *_Nullable JarvisPressShift(void);

NS_ASSUME_NONNULL_END
