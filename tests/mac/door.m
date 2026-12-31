#include "appkit.h"

@interface NSURL : NSObject
- (NSString *)absoluteString;
@end

@interface D : NSObject
@end

@implementation D

- (void)applicationWillFinishLaunching:(id)n {
    printf("begins%s\n", getenv("YX_READY") ? ", and sees the launcher's file" : "");
}

- (void)application:(id)a openURLs:(NSArray *)l {
    for (unsigned long i = 0; i < [l count]; i++)
        printf("link %s\n", [[(NSURL *)[l objectAtIndex:i] absoluteString] UTF8String]);
    fflush(0);
}

- (void)applicationDidFinishLaunching:(id)n {
    printf("begun\n");
    NSWindow *w = [[NSWindow alloc] initWithContentRect:R(0, 0, 300, 200)
                                              styleMask:15
                                                backing:2
                                                  defer:NO];
    [w makeKeyAndOrderFront:nil];
    fflush(0);
}

- (BOOL)applicationShouldHandleReopen:(id)a hasVisibleWindows:(BOOL)v {
    printf("again, %s\n", v ? "seen" : "not seen");
    fflush(0);
    return YES;
}

- (void)applicationWillTerminate:(id)n {
    printf("ends\n");
    fflush(0);
}

@end

@interface NSURL (File)
+ (NSURL *)fileURLWithPath:(NSString *)p;
@end

@interface NSBundle : NSObject
+ (NSBundle *)mainBundle;
- (NSURL *)bundleURL;
- (NSString *)executablePath;
@end

@interface NSRunningApplication : NSObject
+ (NSArray *)runningApplicationsWithBundleIdentifier:(NSString *)i;
- (int)processIdentifier;
- (NSString *)bundleIdentifier;
- (NSURL *)bundleURL;
- (BOOL)terminate;
- (BOOL)isTerminated;
@end

@interface NSWorkspace : NSObject
+ (NSWorkspace *)sharedWorkspace;
- (NSRunningApplication *)launchApplicationAtURL:(NSURL *)u
                                         options:(NSUInteger)o
                                   configuration:(NSDictionary *)c
                                           error:(id *)e;
@end

@interface NSTask : NSObject
+ (NSTask *)launchedTaskWithLaunchPath:(NSString *)p arguments:(NSArray *)a;
@end

@interface NSDictionary (Make)
+ (instancetype)dictionaryWithObjects:(const id *)o forKeys:(const id *)k count:(NSUInteger)n;
@end

extern NSString *const NSWorkspaceLaunchConfigurationArguments;

int unlink(const char *);

static NSArray *all(void) {
    return [NSRunningApplication runningApplicationsWithBundleIdentifier:@"org.yx.door"];
}

static NSRunningApplication *begin(NSURL *u, NSString *link) {
    id e = nil;
    NSRunningApplication *a = [[NSWorkspace sharedWorkspace]
        launchApplicationAtURL:u
                       options:0
                 configuration:link
                                   ? @{NSWorkspaceLaunchConfigurationArguments : @[ link ]}
                                   : @{}
                         error:&e];
    if (!a)
        printf("not started: %s\n", [[e description] UTF8String]);
    return a;
}

static int other(const char *app) {
    NSArray *l = all();
    printf("running %lu\n", [l count]);
    if (![l count])
        return 1;
    NSRunningApplication *a = [l objectAtIndex:0];
    printf("%s %s\n", [a processIdentifier] > 1 && ![a isTerminated] ? "alive" : "dead",
           [[a bundleIdentifier] UTF8String]);
    printf("asked %d\n", [a terminate]);
    for (int i = 0; i < 200 && ![a isTerminated]; i++)
        usleep(10000);
    printf("gone %d, running %lu\n", [a isTerminated], [all() count]);
    a = begin([NSURL fileURLWithPath:[NSString stringWithUTF8String:app]], @"yx-test:second");
    for (int i = 0; i < 300 && ![all() count]; i++)
        usleep(10000);
    printf("again %lu, the same %d\n", [all() count],
           [[all() objectAtIndex:0] processIdentifier] == [a processIdentifier]);
    return 0;
}

int main(int n, const char **v) {
    @autoreleasepool {
        if (n > 2 && !strcmp(v[1], "other"))
            return other(v[2]);

        if (n > 1 && !strcmp(v[1], "later")) {
            usleep(1000000);
            return !begin([[NSBundle mainBundle] bundleURL], nil);
        }
        const char *f = getenv("DOOR_FIRST");
        if (f && !unlink(f)) {
            [NSTask launchedTaskWithLaunchPath:[[NSBundle mainBundle] executablePath]
                                     arguments:@[ @"later" ]];
            return 0;
        }

        NSApplication *a = [NSApplication sharedApplication];
        D *d = [D new];
        [a setDelegate:(id)d];
        [a run];
    }

    return 0;
}
