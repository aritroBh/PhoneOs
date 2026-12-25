#import "RunnerObjC.h"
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

@protocol JarvisEventRecord <NSObject>
- (instancetype)initWithName:(NSString *)name;
- (void)addPointerEventPath:(id)path;
@end

@protocol JarvisEventSynthesizer <NSObject>
- (void)synthesizeEvent:(id)record completion:(void (^)(BOOL done, NSError *_Nullable error))completion;
@end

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
