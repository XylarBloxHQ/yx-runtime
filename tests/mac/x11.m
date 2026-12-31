#include "appkit.h"

@interface NSEvent (Repeat)
- (BOOL)isARepeat;
@end

@interface NSWindow (X11)
- (void)setCollectionBehavior:(NSUInteger)value;
- (void)setDelegate:(id)delegate;
@end

@interface NSPasteboard (X11)
- (NSInteger)clearContents;
- (BOOL)setString:(NSString *)text forType:(NSString *)kind;
- (NSString *)stringForType:(NSString *)kind;
@end

static double turned_x, turned_y;
static BOOL held;

static void say(NSEvent *event, const char *what) {
    NSPoint at = [event locationInWindow];
    printf("%s %g %g\n", what, at.x, at.y);
    fflush(0);
}

static void hold(BOOL on) {
    held = on;
    turned_x = turned_y = 0;
    CGAssociateMouseAndMouseCursorPosition(!on);
}

@interface Page : NSView
@end

@implementation Page

- (BOOL)acceptsFirstResponder {
    return YES;
}

- (void)mouseMoved:(NSEvent *)event {
    if (held) {
        turned_x += [event deltaX];
        turned_y += [event deltaY];
    } else
        say(event, "moved");
}

- (void)mouseDown:(NSEvent *)event {
    say(event, "left down");
}

- (void)mouseUp:(NSEvent *)event {
    say(event, "left up");
}

- (void)rightMouseDown:(NSEvent *)event {
    say(event, "right down");
}

- (void)rightMouseUp:(NSEvent *)event {
    say(event, "right up");
}

- (void)otherMouseDown:(NSEvent *)event {
    say(event, "middle down");
}

- (void)scrollWheel:(NSEvent *)event {
    printf("wheel %g %g\n", [event scrollingDeltaX], [event scrollingDeltaY]);
    fflush(0);
}

- (void)flagsChanged:(NSEvent *)event {
    printf("flags %lx\n", [event modifierFlags] >> 16 & 31);
    fflush(0);
}

- (void)keyDown:(NSEvent *)event {
    const char *text = [[event characters] UTF8String];
    printf("key %s%s\n", text, [event isARepeat] ? " again" : "");
    if (!strcmp(text, "f"))
        [[self window] toggleFullScreen:nil];
    if (!strcmp(text, "h"))
        hold(YES);
    if (!strcmp(text, "j")) {
        printf("turned %g %g\n", turned_x, turned_y);
        hold(NO);
    }
    if (!strcmp(text, "c")) {
        NSPasteboard *board = [NSPasteboard generalPasteboard];
        [board clearContents];
        [board setString:@"copied in yx: ü€" forType:NSPasteboardTypeString];
        printf("copied\n");
    }
    if (!strcmp(text, "v")) {
        NSString *text = [[NSPasteboard generalPasteboard] stringForType:NSPasteboardTypeString];
        printf("pasted %lu %s\n", [text length], [text length] < 99 ? [text UTF8String] : "(long)");
    }
    fflush(0);
}

- (void)keyUp:(NSEvent *)event {
}

@end

@interface Owner : NSObject
@end

@implementation Owner

- (void)windowDidResize:(NSNotification *)note {
    NSWindow *window = [note object];
    NSRect inside = [[window contentView] bounds];
    printf("size %gx%g\n", inside.size.width, inside.size.height);
    fflush(0);
}

- (void)windowDidBecomeKey:(NSNotification *)note {
    printf("focus\n");
    fflush(0);
}

- (void)windowDidResignKey:(NSNotification *)note {
    printf("no focus\n");
    fflush(0);
}

- (BOOL)windowShouldClose:(id)window {
    printf("asked to close\n");
    fflush(0);
    exit(0);
}

@end

int main(void) {
    static Owner *owner;
    owner = [Owner new];
    [NSApplication sharedApplication];
    NSWindow *window = [[NSWindow alloc] initWithContentRect:R(0, 0, 800, 600)
                                                   styleMask:15
                                                     backing:2
                                                       defer:0];
    Page *page = [[Page alloc] initWithFrame:R(0, 0, 800, 600)];
    [window setTitle:@"Fenster ü"];
    [window setCollectionBehavior:1 << 7];
    [window setContentView:page];
    [window setDelegate:owner];
    [window setAcceptsMouseMovedEvents:YES];
    [window makeKeyAndOrderFront:nil];
    [window makeFirstResponder:page];
    [NSApp run];
    return 0;
}
