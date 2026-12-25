#import "RunnerObjC.h"
#import <UIKit/UIKit.h>
#import <XCTest/XCTest.h>

NSException *_Nullable JarvisCatch(NS_NOESCAPE dispatch_block_t work) {
    @try {
        work();
        return nil;
    } @catch (NSException *raised) {
        return raised;
    }
}

// The forms of XCTest's own methods. The classes behind them are found by name at run time.
@protocol JarvisKeyPath <NSObject>
- (instancetype)initForTextInput;
- (void)setModifiers:(unsigned long long)modifiers mergeWithCurrentModifierFlags:(BOOL)merge atOffset:(double)offset;
@end

@protocol JarvisTouchPath <NSObject>
- (instancetype)initForTouchAtPoint:(CGPoint)point offset:(double)offset;
- (void)moveToPoint:(CGPoint)point atOffset:(double)offset;
- (void)liftUpAtOffset:(double)offset;
@end

@protocol JarvisEventRecord <NSObject>
- (instancetype)initWithName:(NSString *)name;
- (instancetype)initWithName:(NSString *)name interfaceOrientation:(NSInteger)orientation;
- (void)addPointerEventPath:(id)path;
- (BOOL)synthesizeWithError:(NSError *_Nullable *_Nullable)error;
@end

@protocol JarvisEventSynthesizer <NSObject>
- (void)synthesizeEvent:(id)record completion:(void (^)(BOOL done, NSError *_Nullable error))completion;
@end

@protocol JarvisDaemonSession <NSObject>
+ (id)sharedSession;
- (id)daemonProxy;
@end

@protocol JarvisPointQuestion <NSObject>
- (void)_XCT_requestElementAtPoint:(CGPoint)point reply:(void (^)(id _Nullable element, NSError *_Nullable error))reply;
@end

/// The first of `names` that no object of `type` answers to.
static NSString *_Nullable Missing(Class type, NSArray<NSString *> *names) {
    for (NSString *name in names) {
        if (![type instancesRespondToSelector:NSSelectorFromString(name)]) return name;
    }
    return nil;
}

static void Say(NSString *_Nullable *_Nullable why, NSString *what) {
    if (why) *why = what;
}

/// An error by its numbers: its words can quote the screen.
static NSString *Numbers(NSError *_Nullable error) {
    return error ? [NSString stringWithFormat:@"%@ %ld", error.domain, (long)error.code] : @"no reason given";
}

JarvisEvent JarvisMoveFinger(const double *positions, NSInteger count, NSString *_Nullable *_Nullable why) {
    Class pathClass = NSClassFromString(@"XCPointerEventPath");
    Class recordClass = NSClassFromString(@"XCSynthesizedEventRecord");
    NSString *missing = Missing(pathClass, @[@"initForTouchAtPoint:offset:", @"moveToPoint:atOffset:", @"liftUpAtOffset:"])
        ?: Missing(recordClass, @[@"initWithName:interfaceOrientation:", @"addPointerEventPath:", @"synthesizeWithError:"]);
    if (missing || count < 1) {
        Say(why, missing ?: @"no positions");
        return JarvisEventNotSent;
    }
    BOOL sent = NO;
    @try {
        id<JarvisTouchPath> path = [(id<JarvisTouchPath>)[pathClass alloc] initForTouchAtPoint:CGPointMake(positions[0], positions[1])
                                                                                        offset:positions[2]];
        for (NSInteger i = 1; i < count; i++) {
            const double *position = positions + 3 * i;
            [path moveToPoint:CGPointMake(position[0], position[1]) atOffset:position[2]];
        }
        [path liftUpAtOffset:positions[3 * count - 1] + 1.0 / 60];
        id<JarvisEventRecord> record = [(id<JarvisEventRecord>)[recordClass alloc] initWithName:@"Jarvis: one finger"
                                                                          interfaceOrientation:UIInterfaceOrientationPortrait];
        [record addPointerEventPath:path];
        sent = YES;
        NSError *error = nil;
        if ([record synthesizeWithError:&error]) return JarvisEventDone;
        Say(why, Numbers(error));
    } @catch (NSException *raised) {
        Say(why, raised.name);
    }
    return sent ? JarvisEventFailed : JarvisEventNotSent;
}

id _Nullable JarvisElementAtPoint(CGPoint point, double seconds, NSString *_Nullable *_Nullable why) {
    Class type = NSClassFromString(@"XCTRunnerDaemonSession");
    if (![type respondsToSelector:@selector(sharedSession)] || ![type instancesRespondToSelector:@selector(daemonProxy)]) {
        Say(why, @"no session with the test service");
        return nil;
    }
    __block id found = nil;
    __block NSError *problem = nil;
    dispatch_semaphore_t answered = dispatch_semaphore_create(0);
    @try {
        id<JarvisDaemonSession> session = [(Class<JarvisDaemonSession>)type sharedSession];
        id<JarvisPointQuestion> service = [session daemonProxy];
        if (!service) {
            Say(why, @"no test service");
            return nil;
        }
        // The answer comes on a queue of its own, so it can be waited for here.
        [service _XCT_requestElementAtPoint:point reply:^(id _Nullable element, NSError *_Nullable error) {
            found = element;
            problem = error;
            dispatch_semaphore_signal(answered);
        }];
    } @catch (NSException *raised) {
        Say(why, raised.name);
        return nil;
    }
    if (dispatch_semaphore_wait(answered, dispatch_time(DISPATCH_TIME_NOW, (int64_t)(seconds * NSEC_PER_SEC))) != 0) {
        Say(why, @"no answer in time");
        return nil;
    }
    if (!found) Say(why, Numbers(problem));
    return found;
}

NSString *_Nullable JarvisPressShift(void) {
    Class pathClass = NSClassFromString(@"XCPointerEventPath");
    Class recordClass = NSClassFromString(@"XCSynthesizedEventRecord");
    SEL modifiers = @selector(setModifiers:mergeWithCurrentModifierFlags:atOffset:);
    if (![pathClass instancesRespondToSelector:@selector(initForTextInput)] || ![pathClass instancesRespondToSelector:modifiers]) {
        return @"no key path";
    }
    if (![recordClass instancesRespondToSelector:@selector(initWithName:)]
        || ![recordClass instancesRespondToSelector:@selector(addPointerEventPath:)]) {
        return @"no event record";
    }
    XCUIDevice *device = XCUIDevice.sharedDevice;
    SEL getter = NSSelectorFromString(@"eventSynthesizer");
    if (![device respondsToSelector:getter]) return @"no event synthesizer";
    @try {
        id<JarvisEventSynthesizer> synthesizer = [device valueForKey:@"eventSynthesizer"];
        if (![synthesizer respondsToSelector:@selector(synthesizeEvent:completion:)]) return @"no event synthesizer";
        id<JarvisKeyPath> path = [(id<JarvisKeyPath>)[pathClass alloc] initForTextInput];
        [path setModifiers:XCUIKeyModifierShift mergeWithCurrentModifierFlags:NO atOffset:0];
        [path setModifiers:0 mergeWithCurrentModifierFlags:NO atOffset:0.05];
        id<JarvisEventRecord> record = [(id<JarvisEventRecord>)[recordClass alloc] initWithName:@"Jarvis: stay awake"];
        [record addPointerEventPath:path];
        [synthesizer synthesizeEvent:record completion:^(BOOL done, NSError *_Nullable error) {}];
        return nil;
    } @catch (NSException *raised) {
        return raised.name;
    }
}
