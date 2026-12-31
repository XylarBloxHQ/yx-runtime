#include "appkit.h"

void NSLog(NSString *, ...);
NSString *NSTemporaryDirectory(void);
unsigned long confstr(int, char *, unsigned long);

@interface NSURL : NSObject
- (NSString *)absoluteString;
@end

@interface D : NSObject
@end

@implementation D

- (void)application:(id)a openURLs:(NSArray *)l {
    for (unsigned long i = 0; i < [l count]; i++)
        NSLog(@"link %@", [(NSURL *)[l objectAtIndex:i] absoluteString]);
}

- (void)applicationDidFinishLaunching:(id)n {
    NSWindow *w = [[NSWindow alloc] initWithContentRect:R(0, 0, 300, 200)
                                              styleMask:15
                                                backing:2
                                                  defer:NO];
    [w makeKeyAndOrderFront:nil];
    char folder[1024] = "";
    confstr(65537, folder, sizeof folder);
    NSLog(@"temporary files in %@ and %s", NSTemporaryDirectory(), folder);
    NSLog(@"begun");
}

- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(id)a {
    return YES;
}

@end

int main(void) {
    @autoreleasepool {
        NSApplication *a = [NSApplication sharedApplication];
        D *d = [D new];
        [a setDelegate:(id)d];
        [a run];
    }

    return 0;
}
