#include "appkit.h"

int CGAssociateMouseAndMouseCursorPosition(int on);
int CGDisplayHideCursor(unsigned d);
int CGWarpMouseCursorPosition(NSPoint p);
int fflush(void *);

@interface Look : NSView {
@public
    double x, y;
    int n, outside;
}
@end

@implementation Look

- (BOOL)acceptsFirstResponder {
    return 1;
}

- (void)add:(NSEvent *)e {
    x += [e deltaX];
    y += [e deltaY];
    n++;
    NSPoint p = [e locationInWindow];
    (void)p;
}

- (void)mouseMoved:(NSEvent *)e {
    [self add:e];
}

- (void)mouseDragged:(NSEvent *)e {
    [self add:e];
}

- (void)rightMouseDragged:(NSEvent *)e {
    [self add:e];
}

- (void)rightMouseDown:(NSEvent *)e {
    x = y = n = 0;
    CGAssociateMouseAndMouseCursorPosition(0);
    printf("right down, captured\n");
    fflush(0);
}

- (void)rightMouseUp:(NSEvent *)e {
    CGAssociateMouseAndMouseCursorPosition(1);
    printf("right up: sum %.1f %.1f in %d events\n", x, y, n);
    fflush(0);
}

- (void)mouseDown:(NSEvent *)e {
    NSPoint p = [e locationInWindow];
    printf("left down at %.0f %.0f\n", p.x, p.y);
    fflush(0);
}

@end

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        NSRect r = {{0, 0}, {800, 600}};
        NSWindow *w = [[NSWindow alloc] initWithContentRect:r styleMask:15 backing:2 defer:NO];
        [(id)w setAcceptsMouseMovedEvents:1];
        Look *v = [[Look alloc] initWithFrame:r];
        [w setContentView:v];
        [w makeKeyAndOrderFront:nil];
        [(id)w makeFirstResponder:v];
        printf("ready\n");
        fflush(0);
        [NSApp run];
    }

    return 0;
}
