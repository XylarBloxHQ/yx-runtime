#include "appkit.h"

id objc_getClass(const char *);

@interface NSURL : NSObject
+ (NSURL *)URLWithString:(NSString *)s;
- (NSString *)absoluteString;
@end

@interface NSDictionary (Literal)
+ (instancetype)dictionaryWithObjects:(const id *)o forKeys:(const id *)k count:(NSUInteger)n;
@end

@interface NSURLRequest : NSObject
+ (NSURLRequest *)requestWithURL:(NSURL *)u;
@end

@interface NSHTTPCookie : NSObject
+ (NSHTTPCookie *)cookieWithProperties:(NSDictionary *)d;
@end

@interface NSHTTPCookieStorage : NSObject
+ (NSHTTPCookieStorage *)sharedHTTPCookieStorage;
- (void)setCookie:(NSHTTPCookie *)c;
@end

@interface CookieStore : NSObject
- (void)setCookie:(NSHTTPCookie *)c completionHandler:(void (^)(void))b;
@end

@interface DataStore : NSObject
+ (DataStore *)defaultDataStore;
- (CookieStore *)httpCookieStore;
@end

@interface WebView : NSView
- (id)loadRequest:(NSURLRequest *)r;
- (void)setNavigationDelegate:(id)d;
@end

@interface Sheet : NSView {
@public
    WebView *web;
}
@end

@implementation Sheet

- (instancetype)initWithFrame:(NSRect)r {
    self = [super initWithFrame:r];
    web = [[objc_getClass("WKWebView") alloc] initWithFrame:[self bounds]];
    [web setAutoresizingMask:18];
    [web setNavigationDelegate:self];
    [self setAutoresizingMask:18];
    [self addSubview:web];
    return self;
}

- (void)webView:(id)w didFinishNavigation:(id)n {
    printf("loaded\n");
    fflush(0);
}

- (void)webView:(id)w didFailProvisionalNavigation:(id)n withError:(id)e {
    printf("not loaded\n");
    fflush(0);
}

- (void)closeButtonAction:(id)s {
    printf("closed\n");
    fflush(0);
    [self removeFromSuperview];
}

@end

@interface D : NSObject
@end

static NSWindow *window;

static void visit(const char *address) {
    Sheet *sheet = [[Sheet alloc] initWithFrame:[[window contentView] bounds]];
    [[window contentView] addSubview:sheet];
    NSURL *u = [NSURL URLWithString:[NSString stringWithUTF8String:address]];
    [sheet->web loadRequest:[NSURLRequest requestWithURL:u]];
}

static NSHTTPCookie *cookie(NSString *name) {
    return [NSHTTPCookie cookieWithProperties:@{
        @"Name" : name,
        @"Value" : @"yes",
        @"Domain" : @"127.0.0.1",
        @"Path" : @"/"
    }];
}

@implementation D

- (void)application:(id)a openURLs:(NSArray *)l {
    for (unsigned long i = 0; i < [l count]; i++) {
        const char *link = [[(NSURL *)[l objectAtIndex:i] absoluteString] UTF8String];
        printf("link %s\n", link);
        if (!strcmp(link, "roblox:visit"))
            visit("https://www.roblox.com/games/servers-section/77?theme=dark");
        if (!strcmp(link, "roblox:unknown"))
            visit("https://www.roblox.com/games/servers-section/78");
    }
    fflush(0);
}

- (void)applicationDidFinishLaunching:(id)n {
    [[NSHTTPCookieStorage sharedHTTPCookieStorage] setCookie:cookie(@"test-login")];
    [[[objc_getClass("WKWebsiteDataStore") defaultDataStore] httpCookieStore]
                setCookie:cookie(@"test-page")
        completionHandler:^{}];
    window = [[NSWindow alloc] initWithContentRect:R(0, 0, 900, 640)
                                         styleMask:15
                                           backing:2
                                             defer:NO];
    [window makeKeyAndOrderFront:nil];
    printf("begun\n");
    fflush(0);
}

@end

int main(void) {
    static D *d;
    d = [D new];
    [[NSApplication sharedApplication] setDelegate:d];
    [NSApp run];
}
