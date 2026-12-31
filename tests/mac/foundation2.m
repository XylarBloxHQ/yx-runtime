#include "foundation.h"

static double now(void) {
    return CFAbsoluteTimeGetCurrent();
}

static double cpu(void) {
    return clock_gettime_nsec_np(12) / 1e9;
}

static int gone;

@interface Obj : NSObject {
@public
    int n;
    id last;
    void *thread;
}
- (void)hit:(id)o;
- (void)tick:(NSTimer *)t;
@end

@implementation Obj

- (void)hit:(id)o {
    n++;
    last = o;
    thread = (void *)(long)pthread_main_np();
}

- (void)tick:(NSTimer *)t {
    n++;
    last = [t userInfo];
    if (n == 3)
        [t invalidate];
}

- (void)dealloc {
    gone++;
}

@end

static int performs, cancels;

static void perform(void *i) {
    performs++;
}

static void cancel(void *i, CFTypeRef l, CFTypeRef m) {
    cancels++;
}

static CFTypeRef src;
static Obj *shared;

static void *poke(void *a) {
    usleep(50000);
    CFRunLoopSourceSignal(src);
    CFRunLoopWakeUp(CFRunLoopGetMain());
    return 0;
}

static void *stopper(void *a) {
    usleep(30000);
    CFRunLoopStop(CFRunLoopGetMain());
    return 0;
}

static void *sender(void *a) {
    @autoreleasepool {
        [shared performSelectorOnMainThread:@selector(hit:) withObject:@"x" waitUntilDone:YES];
        return (void *)(long)shared->n;
    }
}

static void *own(void *a) {
    @autoreleasepool {
        int f = CFRunLoopRunInMode(kCFRunLoopDefaultMode, 1, 0);
        __block int k = 0;
        [NSTimer scheduledTimerWithTimeInterval:0.01
                                        repeats:YES
                                          block:^(NSTimer *t) {
                                              if (++k == 4)
                                                  [t invalidate];
                                          }];
        double s = now();
        int g = CFRunLoopRunInMode(kCFRunLoopDefaultMode, 5, 0);
        Obj *o = [Obj new];
        [o performSelector:@selector(hit:) withObject:nil afterDelay:100];
        return (void *)(long)(f == 1 && k == 4 && g == 1 && now() - s < 1);
    }
}

int main(void) {
    @autoreleasepool {
        __block int k = 0;
        double s = now();
        NSTimer *t = [NSTimer scheduledTimerWithTimeInterval:0.01
                                                     repeats:YES
                                                       block:^(NSTimer *t) { k++; }];
        OK(CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.205, 0) == 3);
        OK(k >= 19 && k <= 21);
        OK(now() - s < 0.3);
        [t invalidate];
        OK(![t isValid]);
        int k0 = k;
        CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.03, 0);
        OK(k == k0);
        @autoreleasepool {
            Obj *o = [Obj new];
            [NSTimer scheduledTimerWithTimeInterval:0.001
                                             target:o
                                           selector:@selector(tick:)
                                           userInfo:@"info"
                                            repeats:YES];
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, 0);
            OK(o->n == 3 && [o->last isEqual:@"info"]);
            o = nil;
        }

        OK(gone == 1);
        @autoreleasepool {
            Obj *o = [Obj new];
            [o performSelector:@selector(hit:) withObject:@"a" afterDelay:0];
            [o performSelector:@selector(hit:) withObject:@"b" afterDelay:0.01];
            [NSObject cancelPreviousPerformRequestsWithTarget:o
                                                     selector:@selector(hit:)
                                                       object:@"b"];
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, 0);
            OK(o->n == 1);
        }

        OK(gone == 2);
        void *ctx[10] = {0};
        ctx[8] = cancel;
        ctx[9] = perform;
        src = CFRunLoopSourceCreate(0, 0, ctx);
        CFRunLoopAddSource(CFRunLoopGetMain(), src, kCFRunLoopCommonModes);
        void *th, *r;
        pthread_create(&th, 0, poke, 0);
        s = now();
        OK(CFRunLoopRunInMode(kCFRunLoopDefaultMode, 5, 1) == 4);
        OK(performs == 1 && now() - s > 0.04 && now() - s < 0.2);
        pthread_join(th, 0);
        pthread_create(&th, 0, stopper, 0);
        s = now();
        OK(CFRunLoopRunInMode(kCFRunLoopDefaultMode, 5, 1) == 2 && now() - s < 0.2);
        pthread_join(th, 0);
        CFRunLoopSourceInvalidate(src);
        CFRelease(src);
        OK(cancels == 3);

        __block int q = 0;
        dispatch_async(MAINQ, ^{
            q++;
            dispatch_async(MAINQ, ^{
                q += 10;
                CFRunLoopStop(CFRunLoopGetMain());
            });
        });

        OK(CFRunLoopRunInMode(kCFRunLoopDefaultMode, 5, 0) == 2 && q == 11);
        dispatch_after(dispatch_time(0, 20000000), MAINQ, ^{
            q = 5;
            CFRunLoopStop(CFRunLoopGetMain());
        });
        s = now();
        CFRunLoopRunInMode(kCFRunLoopDefaultMode, 5, 0);
        OK(q == 5 && now() - s > 0.015 && now() - s < 0.2);
        shared = [Obj new];
        pthread_create(&th, 0, sender, 0);
        [[NSRunLoop currentRunLoop] performBlock:^{ q = 6; }];
        s = now();
        while (!shared->n && now() - s < 2)
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 1, 1);
        pthread_join(th, &r);
        OK(r == (void *)1 && shared->thread && q == 6 && now() - s < 0.5);

        NSMutableString *log = [NSMutableString string];
        CFTypeRef ob = CFRunLoopObserverCreateWithHandler(
            0, 0xff, 1, 0, ^(CFTypeRef o, unsigned long a) { [log appendFormat:@"%lu ", a]; });
        CFRunLoopAddObserver(CFRunLoopGetMain(), ob, (__bridge CFTypeRef) @"MyMode");
        __block int inner = 0;
        CFRunLoopPerformBlock(CFRunLoopGetMain(), (__bridge CFTypeRef) @"MyMode", ^{
            inner = CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.01, 0);
            STR([[NSRunLoop currentRunLoop] currentMode], @"MyMode");
        });
        NSTimer *mt = [NSTimer timerWithTimeInterval:0.02 repeats:NO block:^(NSTimer *t){}];
        [[NSRunLoop mainRunLoop] addTimer:mt forMode:@"MyMode"];
        OK(CFRunLoopRunInMode((__bridge CFTypeRef) @"MyMode", 1, 0) == 1);
        OK(inner == 3);
        STR(log, @"1 2 4 32 64 128 ");
        OK([[NSRunLoop mainRunLoop] currentMode] == nil && ![mt isValid]);
        pthread_create(&th, 0, own, 0);
        pthread_join(th, &r);
        OK(r == (void *)1);
        OK(gone == 3);

        double c = cpu();
        s = now();
        CFRunLoopRunInMode(kCFRunLoopDefaultMode, 1, 0);
        c = cpu() - c;
        OK(now() - s >= 0.999 && now() - s < 1.1);
        OK(c < 0.002);
        printf("idle second: %.0f us of processor time\n", c * 1e6);
        c = cpu();
        k = 0;
        s = now();
        while (k < 100000) {
            dispatch_async(MAINQ, ^{ k++; });
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0, 1);
        }
        printf("one pass with one block: %.2f us\n", (now() - s) * 10);
    }

    printf(bad ? "foundation2: %d problems\n" : "foundation2 ok\n", bad);
    return bad ? 1 : 0;
}
