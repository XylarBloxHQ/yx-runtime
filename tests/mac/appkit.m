#include "appkit.h"

static int bad, step, input, order, links, moves, areas, rects;
static double sumx, sumy, linkfirst, linklast;
static char log_[4096];
static NSWindow *win;
static NSCursor *hand, *other;

#define OK(...)                                                   \
    do {                                                          \
        if (!(__VA_ARGS__)) {                                     \
            bad++;                                                \
            printf("FAIL line %d: %s\n", __LINE__, #__VA_ARGS__); \
        }                                                         \
    } while (0)

static void note(const char *s) {
    unsigned long n = strlen(log_);
    snprintf(log_ + n, sizeof log_ - n, "%s ", s);
}

static void say(const char *s) {
    write(input, s, strlen(s));
    write(input, "\n", 1);
}

static void later(double s, void (^b)(void)) {
    dispatch_after(dispatch_time(0, (long long)(s * 1e9)), &_dispatch_main_q, b);
}

static int is(const char *want) {
    int r = !strcmp(log_, want);
    if (!r)
        printf("got  \"%s\"\nwant \"%s\"\n", log_, want);
    log_[0] = 0;
    return r;
}

@interface NSApplication (Updates)
- (void)updateWindows;
- (void)postEvent:(NSEvent *)event atStart:(BOOL)first;
- (void)discardEventsMatchingMask:(NSUInteger)mask beforeEvent:(NSEvent *)event;
@end

@interface NSEvent (Posting)
+ (NSEvent *)otherEventWithType:(NSUInteger)kind
                       location:(NSPoint)point
                  modifierFlags:(NSUInteger)flags
                      timestamp:(double)time
                   windowNumber:(NSInteger)number
                        context:(id)context
                        subtype:(short)subtype
                          data1:(NSInteger)a
                          data2:(NSInteger)b;
@end

static void checkPosting(void) {
    NSUInteger mask = 1UL << 15;
    NSEvent *event = [NSEvent otherEventWithType:15
                                        location:(NSPoint){0, 0}
                                   modifierFlags:0
                                       timestamp:0
                                    windowNumber:0
                                         context:nil
                                         subtype:0
                                           data1:1
                                           data2:2];
    [NSApp postEvent:event atStart:YES];
    OK([NSApp nextEventMatchingMask:mask untilDate:nil inMode:NSDefaultRunLoopMode
                            dequeue:NO] == event);
    OK([NSApp nextEventMatchingMask:mask untilDate:nil inMode:NSDefaultRunLoopMode
                            dequeue:YES] == event);
    [NSApp postEvent:event atStart:NO];
    [NSApp discardEventsMatchingMask:mask beforeEvent:nil];
    OK(![NSApp nextEventMatchingMask:mask untilDate:nil inMode:NSDefaultRunLoopMode dequeue:YES]);
}

@interface Box : NSView {
@public
    NSTrackingArea *area;
    NSPoint at;
    NSEvent *last;
    int draws;
}
- (void)tick:(CADisplayLink *)l;
@end

@implementation Box

- (BOOL)acceptsFirstResponder {
    return YES;
}

- (void)drawRect:(NSRect)r {
    draws++;
    [[NSColor colorWithRed:0.1 green:0.2 blue:0.6 alpha:1] set];
    NSRectFill([self bounds]);
    [[NSColor whiteColor] set];
    NSRectFill(R(10, 10, 60, 20));
}

- (void)updateTrackingAreas {
    areas++;
    if (area)
        [self removeTrackingArea:area];
    area = [[NSTrackingArea alloc] initWithRect:[self bounds] options:0x83 owner:self userInfo:nil];
    [self addTrackingArea:area];
}

- (void)resetCursorRects {
    rects++;
    [self addCursorRect:[self bounds] cursor:other ? other : hand];
}

- (void)keep:(NSEvent *)e {
    last = e;
    at = [self convertPoint:[e locationInWindow] fromView:nil];
}

- (void)mouseEntered:(NSEvent *)e {
    note("enter");
}

- (void)mouseExited:(NSEvent *)e {
    note("exit");
}

- (void)mouseMoved:(NSEvent *)e {
    [self keep:e];
    sumx += [e deltaX];
    sumy += [e deltaY];
    if (!moves++)
        note("moved");
}

- (void)mouseDragged:(NSEvent *)e {
    [self keep:e];
    note("drag");
}

- (void)mouseDown:(NSEvent *)e {
    [self keep:e];
    note([e clickCount] == 2 ? "down2" : "down");
}

- (void)mouseUp:(NSEvent *)e {
    [self keep:e];
    note("up");
}

- (void)rightMouseDown:(NSEvent *)e {
    note("rdown");
}

- (void)rightMouseUp:(NSEvent *)e {
    note("rup");
}

- (void)otherMouseDown:(NSEvent *)e {
    char b[16];
    snprintf(b, 16, "o%ld", [e buttonNumber]);
    note(b);
}

- (void)otherMouseUp:(NSEvent *)e {
    note("oup");
}

- (void)scrollWheel:(NSEvent *)e {
    char b[32];
    snprintf(b, 32, "scroll%g,%g", [e scrollingDeltaX], [e scrollingDeltaY]);
    note(b);
}

- (void)keyDown:(NSEvent *)e {
    char b[64];
    snprintf(b, 64, "key%x:%s", [e keyCode], [[e characters] UTF8String]);
    note(b);
    last = e;
}

- (void)keyUp:(NSEvent *)e {
    note("keyup");
}

- (void)flagsChanged:(NSEvent *)e {
    char b[32];
    snprintf(b, 32, "flags%lx", [e modifierFlags] & 0xffffff & ~0x100ul);
    note(b);
}

- (void)tick:(CADisplayLink *)l {
    if (!links++)
        linkfirst = [l timestamp];
    linklast = [l timestamp];
    if (links == 41)
        [l invalidate];
}

@end

@interface Delegate : NSObject
@end

static Box *box;
static NSView *inner;
static NSTextView *field;
static int sheet = -1;

@implementation Delegate

- (void)applicationWillFinishLaunching:(NSNotification *)n {
    OK(order++ == 0);
}

- (void)windowDidBecomeKey:(NSNotification *)n {
    note("key");
}

- (void)windowDidResize:(NSNotification *)n {
    note("resize");
}

- (void)windowWillEnterFullScreen:(NSNotification *)n {
    note("willfull");
}

- (void)windowDidEnterFullScreen:(NSNotification *)n {
    note("full");
}

- (void)windowWillExitFullScreen:(NSNotification *)n {
    note("willsmall");
}

- (void)windowDidExitFullScreen:(NSNotification *)n {
    note("small");
}

- (void)applicationDidBecomeActive:(NSNotification *)n {
    note("active");
}

- (BOOL)windowShouldClose:(NSWindow *)w {
    note("ask");
    return YES;
}

- (void)windowWillClose:(NSNotification *)n {
    note("closing");
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)a {
    note("last");
    return YES;
}

- (NSUInteger)applicationShouldTerminate:(NSApplication *)a {
    note("quit?");
    return 1;
}

- (void)applicationWillTerminate:(NSNotification *)n {
    OK(is("ask closing last quit? "));
    printf(bad ? "appkit: %d problems\n" : "appkit ok\n", bad);
    fflush(0);
    if (bad)
        exit(1);
}

- (void)textDidChange:(NSNotification *)n {
    note("text");
}

- (void)applicationDidFinishLaunching:(NSNotification *)n {
    OK(order++ == 1);
    NSScreen *s = [NSScreen mainScreen];
    NSRect f = [s frame];
    printf("screen %gx%g scale %g, %ld Hz, %s\n", f.size.width, f.size.height,
           [s backingScaleFactor], [s maximumFramesPerSecond], [[s localizedName] UTF8String]);
    NSRect d = CGDisplayBounds(CGMainDisplayID());
    OK(d.size.width == f.size.width && d.size.height == f.size.height);
    win = [[NSWindow alloc] initWithContentRect:R(100, 100, 800, 600)
                                      styleMask:15
                                        backing:2
                                          defer:NO];
    [win setReleasedWhenClosed:NO];
    [win setTitle:@"Tëst"];
    [win setDelegate:self];
    [win setContentMinSize:(NSSize){200, 100}];
    OK([[win title] isEqualToString:@"Tëst"]);
    NSBitmapImageRep *rep =
        [[NSBitmapImageRep alloc] initWithBitmapDataPlanes:0
                                                pixelsWide:32
                                                pixelsHigh:32
                                             bitsPerSample:8
                                           samplesPerPixel:4
                                                  hasAlpha:YES
                                                  isPlanar:NO
                                            colorSpaceName:@"NSDeviceRGBColorSpace"
                                              bitmapFormat:0
                                               bytesPerRow:128
                                              bitsPerPixel:32];
    unsigned char *p = [rep bitmapData];
    for (int i = 0; i < 1024; i++) {
        p[i * 4] = 255;
        p[i * 4 + 1] = i % 32 < 16 ? 0 : 200;
        p[i * 4 + 2] = 0;
        p[i * 4 + 3] = 255;
    }

    NSImage *im = [[NSImage alloc] initWithSize:(NSSize){32, 32}];
    [im addRepresentation:rep];
    hand = [[NSCursor alloc] initWithImage:im hotSpot:(NSPoint){16, 16}];
    box = [[Box alloc] initWithFrame:R(0, 0, 400, 300)];
    [box setAutoresizingMask:18];
    [[win contentView] addSubview:box];
    OK([box superview] == [win contentView] && [box window] == win &&
       [box nextResponder] == [win contentView] && [[win contentView] nextResponder] == win);
    inner = [[NSView alloc] initWithFrame:R(500, 100, 200, 100)];
    [inner setAutoresizingMask:5];
    [inner setWantsLayer:YES];
    [[inner layer] setBackgroundColor:[[NSColor redColor] CGColor]];
    [[inner layer] setCornerRadius:20];
    [[win contentView] addSubview:inner];
    field = [[NSTextView alloc] initWithFrame:R(500, 300, 250, 60)];
    [field setDelegate:self];
    [[win contentView] addSubview:field];
    OK([[win contentView] hitTest:(NSPoint){20, 20}] == box &&
       [[win contentView] hitTest:(NSPoint){510, 110}] == inner &&
       [[win contentView] hitTest:(NSPoint){450, 20}] == [win contentView]);
    [win makeKeyAndOrderFront:nil];
    [win makeFirstResponder:box];
    OK([win isVisible]);
    [self next];
}

- (void)next {
    printf("step %d\n", step);
    fflush(0);
    switch (step++) {
    case 0: {
        later(0.3, ^{ [self next]; });
        break;
    }
    case 1: {
        checkPosting();
        printf("window %gx%g\n", [win frame].size.width, [win frame].size.height);
        log_[0] = 0;
        say("move 100 400");
        say("rel 0 0");
        say("move 110 390");
        later(0.1, ^{ [self next]; });
        break;
    }
    case 2: {
        {
            NSRect b = [box bounds];
            BOOL x11 = getenv("DISPLAY") != 0;
            OK(is(x11 ? "enter moved " : "key active enter moved "));
            OK([win isKeyWindow] && [NSApp isActive] && [NSApp keyWindow] == win);
            OK(x11 || sumx == 110 && sumy == 390);
            NSPoint l = [box->last locationInWindow];
            OK(l.x == 110 && l.y == [win frame].size.height - 390 && box->at.x == 110);
            OK([NSCursor currentCursor] == hand);
            (void)b;
            NSPoint m = [NSEvent mouseLocation];
            OK(m.x == [win frame].origin.x + 110 && m.y == [win frame].origin.y + l.y);
            OK([NSWindow windowNumberAtPoint:m
                   belowWindowWithWindowNumber:0] == [win windowNumber]);
            say("down 1");
            say("move 120 380");
            say("up 1");
            say("down 1");
            say("up 1");
            say("down 3");
            say("up 3");
            say("down 2");
            say("up 2");
            say("down 4");
            say("up 4");
            say("wheel 1 0");
            say("wheel -2 0");
            later(0.1, ^{ [self next]; });
            break;
        }
    }
    case 3: {
        OK(is("down drag up down up rdown rup o2 oup o3 oup scroll0,-1 scroll0,2 "));
        say("down 1");
        say("up 1");
        say("down 1");
        say("up 1");
        later(0.1, ^{ [self next]; });
        break;
    }
    case 4: {
        OK(is("down up down2 up "));
        say("key 30");
        say("press 42");
        say("key 30");
        say("release 42");
        say("press 29");
        say("key 46");
        say("release 29");
        later(0.1, ^{ [self next]; });
        break;
    }
    case 5: {
        OK(is("key0:a keyup flags20002 key0:A keyup flags0 flags40001 key8:\x03 keyup flags0 "));
        OK(!CGEventSourceKeyState(0, 0));
        say("press 17");
        later(0.05, ^{
            OK(CGEventSourceKeyState(0, 13));
            [self next];
        });
        break;
    }

    case 6: {
        {
            say("release 17");
            NSRect f = [win frame];
            double h = [[NSScreen mainScreen] frame].size.height;
            later(0.05, ^{
                log_[0] = 0;
                CGAssociateMouseAndMouseCursorPosition(0);
                NSPoint o = [NSEvent mouseLocation], c = {f.origin.x + 200, h - (f.origin.y + 100)};
                CGWarpMouseCursorPosition(c);
                sumx = sumy = moves = 0;
                double jx = c.x - o.x, jy = c.y - (h - o.y);
                for (int i = 0; i < 10; i++)
                    say("rel 0.4 -0.3");
                later(0.1, ^{
                    OK(fabs(sumx - jx - 4) < 1.01 && fabs(sumy - jy + 3) < 1.01);
                    if (bad)
                        printf("sums %g %g jump %g %g\n", sumx, sumy, jx, jy);
                    NSPoint m = [NSEvent mouseLocation];
                    OK(m.x == c.x && m.y == h - c.y);
                    say("rel 100 50");
                    double x = sumx;
                    later(0.05, ^{
                        OK(fabs(sumx - x - 100) < 1.01);
                        NSPoint m = [NSEvent mouseLocation];
                        OK(m.x == c.x);
                        CGAssociateMouseAndMouseCursorPosition(1);
                        [self next];
                    });
                });
            });

            break;
        }
    }
    case 7: {
        log_[0] = 0;
        [win setContentSize:(NSSize){700, 500}];
        later(0.2, ^{
            NSRect f = [box frame], w = [win frame];
            printf("now %gx%g box %gx%g\n", w.size.width, w.size.height, f.size.width,
                   f.size.height);
            log_[0] = 0;
            say("key 87");
            later(0.4, ^{ [self next]; });
        });

        break;
    }
    case 8: {
        OK(([win styleMask] & (1 << 14)) != 0);
        {
            NSRect f = [win frame];
            OK(f.size.width == 1920 && f.size.height == 1080 && f.origin.x == 0 && f.origin.y == 0);
        }

        printf("fullscreen: %s\n", log_);
        log_[0] = 0;
        [win toggleFullScreen:nil];
        later(0.4, ^{ [self next]; });
        break;
    }
    case 9: {
        OK(!([win styleMask] & (1 << 14)));
        printf("back: %s\n", log_);
        log_[0] = 0;
        [win makeFirstResponder:field];
        OK([win firstResponder] == field);
        say("key 35");
        say("key 18");
        say("key 38");
        say("key 38");
        say("key 24");
        later(0.1, ^{ [self next]; });
        break;
    }
    case 10: {
        static int patience = 30;
        if (![[field string] isEqualToString:@"hello"] && patience-- > 0) {
            step--;
            later(0.1, ^{ [self next]; });
            break;
        }
        OK([[field string] isEqualToString:@"hello"]);
        OK([field selectedRange].location == 5);
        OK(is("text text text text text "));
        say("press 29");
        say("key 30");
        say("key 46");
        say("release 29");
        say("key 106");
        say("key 57");
        say("press 29");
        say("key 47");
        say("release 29");
        later(0.3, ^{ [self next]; });
        break;
    }
    case 11: {
        printf("text \"%s\"\n", [[field string] UTF8String]);
        OK([[field string] isEqualToString:@"hello hello"]);
        OK([[[NSPasteboard generalPasteboard] stringForType:NSPasteboardTypeString]
            isEqualToString:@"hello"]);
        [win makeFirstResponder:box];
        CADisplayLink *l = [box displayLinkWithTarget:box selector:@selector(tick:)];
        [l addToRunLoop:nil forMode:nil];
        later(0.4, ^{ [self next]; });
        break;
    }
    case 12: {
        printf("display link: %d calls, %.3f ms each\n", links, (linklast - linkfirst) / 40 * 1000);
        OK(links == 41 && fabs((linklast - linkfirst) / 40 -
                               1.0 / [[NSScreen mainScreen] maximumFramesPerSecond]) < 0.0005);
        {
            NSPanel *p = [[NSPanel alloc] initWithContentRect:R(0, 0, 300, 120)
                                                    styleMask:1
                                                      backing:2
                                                        defer:NO];
            [p setReleasedWhenClosed:NO];
            [win beginSheet:p completionHandler:^(NSInteger c) { sheet = (int)c; }];
            later(0.2, ^{
                if (getenv("SHOT")) {
                    char b[300];
                    snprintf(b, 300, "grim %s", getenv("SHOT"));
                    system(b);
                }

                [win endSheet:p returnCode:7];
                later(0.2, ^{
                    OK(sheet == 7);
                    [self next];
                });
            });
        }

        break;
    }

    case 13: {
        say("move 110 390");
        later(0.1, ^{
            OK([NSCursor currentCursor] == hand);
            log_[0] = 0;
            int a = areas, r = rects;
            [NSApp updateWindows];
            [NSApp updateWindows];
            OK(areas == a && rects == r);
            other = [NSCursor IBeamCursor];
            [win invalidateCursorRectsForView:box];
            [NSApp updateWindows];
            OK(areas == a && rects == r + 1);
            later(0.05, ^{
                OK(rects == r + 1);
                OK(areas == a);
                OK([NSCursor currentCursor] == other);
                OK(is(""));
                other = nil;
                [self next];
            });
        });

        break;
    }
    case 14: {
        log_[0] = 0;
        OK([[NSApp windows] containsObject:win]);
        [win performClose:nil];
        break;
    }
    }
}

@end

int main(int n, char **a) {
    @autoreleasepool {
        const char *p = getenv("YX_TEST_INPUT");
        input = p ? open(p, 2) : -1;
        NSApplication *app = [NSApplication sharedApplication];
        OK(app == NSApp);
        static Delegate *d;
        d = [Delegate new];
        [app setDelegate:d];
        [app run];
    }

    return 9;
}
