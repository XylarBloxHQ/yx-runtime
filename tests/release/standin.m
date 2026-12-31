#import <Cocoa/Cocoa.h>

@interface Standin : NSObject <NSApplicationDelegate>
@property NSWindow *window;
@end

@implementation Standin

- (void)write:(NSString *)line {
    NSString *path = [NSHomeDirectory() stringByAppendingPathComponent:@"standin.log"];
    FILE *file = fopen(path.UTF8String, "a");
    fprintf(file, "%s\n", line.UTF8String);
    fclose(file);
}

- (void)applicationDidFinishLaunching:(NSNotification *)news {
    self.window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 500, 300)
                                              styleMask:NSWindowStyleMaskTitled
                                                backing:NSBackingStoreBuffered
                                                  defer:NO];
    self.window.title = @"Stand-in for Roblox";
    [self.window center];
    [self.window makeKeyAndOrderFront:nil];
    [self write:@"started"];
}

- (void)application:(NSApplication *)application openURLs:(NSArray<NSURL *> *)links {
    for (NSURL *link in links)
        [self write:[@"link " stringByAppendingString:link.absoluteString]];
}

- (void)applicationWillTerminate:(NSNotification *)news {
    [self write:@"ended"];
}

@end

int main(void) {
    @autoreleasepool {
        NSApplication *application = [NSApplication sharedApplication];
        Standin *standin = [Standin new];
        application.delegate = standin;
        application.activationPolicy = NSApplicationActivationPolicyRegular;
        [application run];
    }
    return 0;
}
