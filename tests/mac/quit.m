#include "appkit.h"

dispatch_queue_t dispatch_get_global_queue(long, unsigned long);
int atoi(const char *);
long write(int, const void *, unsigned long);
void (*signal(int, void (*)(int)))(int);

#define MAIN (&_dispatch_main_q)

#define SIGTERM 15

static int way;
static NSWindow *w;

static void swallow(int number) {
    write(1, "signal\n", 7);
}

@interface NSApplication (Later)
- (void)replyToApplicationShouldTerminate:(BOOL)y;
- (void)terminate:(id)s;
- (void)stop:(id)s;
@end

@interface NSWindow (Close)
- (void)performClose:(id)s;
@end

@interface D : NSObject
@end

@implementation D

- (void)applicationDidFinishLaunching:(id)n {
    if (way == 6) {
        [[NSApplication sharedApplication] stop:nil];
        return;
    }
    w = [[NSWindow alloc] initWithContentRect:R(0, 0, 300, 200) styleMask:15 backing:2 defer:NO];
    [w setDelegate:(id)self];
    [w makeKeyAndOrderFront:nil];
    printf("up\n");
    fflush(0);
    if (way == 1 || way == 3 || way == 4)
        dispatch_after(dispatch_time(0, 300000000), MAIN, ^{
            [w performClose:nil];
            printf("closed\n");
            fflush(0);
        });
    if (way == 5)
        signal(SIGTERM, swallow);
    if (way == 2)
        dispatch_async(MAIN, ^{ [[NSApplication sharedApplication] terminate:nil]; });
}

- (BOOL)windowShouldClose:(id)s {
    printf("close?\n");
    fflush(0);
    return YES;
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(id)a {
    printf("last\n");
    fflush(0);
    return way != 4;
}

- (NSUInteger)applicationShouldTerminate:(id)a {
    if (way >= 4) {
        printf("quit? yes\n");
        fflush(0);
        return 1;
    }

    printf("quit? later\n");
    fflush(0);
    if (way == 3)
        return 2;
    dispatch_after(dispatch_time(0, 200000000), dispatch_get_global_queue(0, 0), ^{
        dispatch_async(MAIN, ^{
            printf("ready\n");
            fflush(0);
            dispatch_async(MAIN, ^{
                [[NSApplication sharedApplication] replyToApplicationShouldTerminate:YES];
            });
        });
    });

    return 2;
}

- (void)applicationWillTerminate:(id)n {
    printf("ends\n");
    fflush(0);
}

@end

int main(void) {
    @autoreleasepool {
        const char *e = getenv("QUIT_WAY");
        way = e ? atoi(e) : 5;
        NSApplication *a = [NSApplication sharedApplication];
        D *d = [D new];
        [a setDelegate:(id)d];
        [a run];
        printf("goes on\n");
    }

    return 0;
}
