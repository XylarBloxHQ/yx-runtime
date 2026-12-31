#include "appkit.h"

static int moves;
static double sum_x, sum_y;
static int seconds = 3;

@interface Page : NSView
@end

@implementation Page

- (BOOL)acceptsFirstResponder {
    return YES;
}

- (void)mouseMoved:(NSEvent *)event {
    moves++;
    sum_x += [event deltaX];
    sum_y += [event deltaY];
}

- (void)mouseDown:(NSEvent *)event {
    NSPoint at = [event locationInWindow];
    printf("down at %g %g, %s\n", at.x, at.y, moves > 0 ? "moved before" : "never moved");
    printf("moved by %g %g in total\n", sum_x, sum_y);
    printf("%d moves\n", moves);
    fflush(0);
    moves = sum_x = sum_y = 0;
}

- (void)keyDown:(NSEvent *)event {
    const char *text = [[event characters] UTF8String];
    if (!strcmp(text, "q"))
        exit(0);
    printf("busy\n");
    fflush(0);
    usleep(1000000 * seconds);
    printf("free again\n");
    fflush(0);
}

@end

int main(int count, char **words) {
    if (count > 1)
        seconds = words[1][0] - '0';
    @autoreleasepool {
        NSApplication *app = [NSApplication sharedApplication];
        NSRect frame = R(0, 0, 800, 600);
        NSWindow *window = [[NSWindow alloc] initWithContentRect:frame
                                                       styleMask:15
                                                         backing:2
                                                           defer:NO];
        Page *page = [[Page alloc] initWithFrame:frame];
        [window setAcceptsMouseMovedEvents:YES];
        [window setContentView:page];
        [window makeFirstResponder:page];
        [window makeKeyAndOrderFront:nil];
        printf("ready\n");
        fflush(0);
        [app run];
    }
}
