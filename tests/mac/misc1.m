#include "foundation.h"

#define C(n) ((id)NSClassFromString(@n))

extern Class NSClassFromString(NSString *);
extern int pthread_main_np(void);
int mkdir(const char *, int);
int usleep(unsigned);
char *getenv(const char *);
id dispatch_queue_create(const char *, id);

@protocol All
+ (id)currentDevice;
- (BOOL)isSupported;
- (void)generateTokenWithCompletionHandler:(void (^)(NSData *, NSError *))b;
+ (id)modelWithContentsOfURL:(id)u error:(NSError **)e;
+ (NSInteger)authorizationStatusForEntityType:(NSInteger)t;
- (void)requestAccessForEntityType:(NSInteger)t completionHandler:(void (^)(BOOL, NSError *))b;
- (BOOL)enumerateContactsWithFetchRequest:(id)r error:(NSError **)e usingBlock:(id)b;
+ (id)mainAppService;
- (NSInteger)status;
- (BOOL)registerAndReturnError:(NSError **)e;
+ (NSArray *)devicesWithMediaType:(id)t;
+ (NSInteger)authorizationStatusForMediaType:(id)t;
+ (id)deviceInputWithDevice:(id)d error:(NSError **)e;
- (void)startRunning;
- (BOOL)isRunning;
- (BOOL)canAddOutput:(id)o;
- (void)addOutput:(id)o;
- (NSArray *)outputs;
+ (id)currentNotificationCenter;
- (void)requestAuthorizationWithOptions:(NSUInteger)o
                      completionHandler:(void (^)(BOOL, NSError *))b;
- (void)getNotificationSettingsWithCompletionHandler:(void (^)(id))b;
- (NSInteger)authorizationStatus;
- (void)addNotificationRequest:(id)r withCompletionHandler:(void (^)(NSError *))b;
+ (id)requestWithIdentifier:(id)i content:(id)c trigger:(id)t;
- (void)setTitle:(id)t;
- (void)setBody:(id)t;
- (void)setUserInfo:(id)t;
- (id)content;
- (NSString *)title;
- (void)setDelegate:(id)d;
- (id)notification;
- (id)request;
- (NSString *)actionIdentifier;
- (NSString *)identifier;
- (id)initWithConfiguration:(id)c;
- (id)initWithFrame:(NSRect)r configuration:(id)c;
- (void)setNavigationDelegate:(id)d;
- (id)loadRequest:(id)r;
- (id)configuration;
- (id)websiteDataStore;
- (id)httpCookieStore;
- (id)userContentController;
- (id)preferences;
- (void)setCookie:(id)c completionHandler:(void (^)(void))b;
- (void)getAllCookies:(void (^)(NSArray *))b;
- (void)evaluateJavaScript:(id)j completionHandler:(void (^)(id, NSError *))b;
- (id)valueForKey:(id)k;
- (void)setValue:(id)v forKey:(id)k;
- (NSArray *)subviews;
+ (id)cookieWithProperties:(id)d;
+ (id)nonPersistentDataStore;
@end

#define UNTIL(x)                                                   \
    do {                                                           \
        for (int _i = 0; _i < 300 && !(x); _i++)                   \
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.01, 1);    \
        if (!(x)) {                                                \
            bad++;                                                 \
            printf("FAIL line %d: %s never came\n", __LINE__, #x); \
        }                                                          \
    } while (0)

@interface WKWebView : NSObject
@end

@interface Ad : WKWebView
@end

@implementation Ad
@end

@interface Page : NSObject {
@public
    char seen[16];
    int steps, failed, picked, answered;
    __strong NSString *action;
}
@end

@implementation Page

- (void)webView:(id)w didStartProvisionalNavigation:(id)n {
    seen[steps++] = 's';
}

- (void)webView:(id)w didFailProvisionalNavigation:(id)n withError:(NSError *)e {
    seen[steps++] = 'x';
    failed = [e code];
}

- (void)webView:(id)w didCommitNavigation:(id)n {
    seen[steps++] = 'c';
}

- (void)webView:(id)w didFinishNavigation:(id)n {
    seen[steps++] = 'f';
}

- (void)picker:(id)p didFinishPicking:(NSArray *)a {
    picked = 1 + [a count];
}

- (void)userNotificationCenter:(id)c
    didReceiveNotificationResponse:(id<All>)r
             withCompletionHandler:(void (^)(void))b {
    action = [r actionIdentifier];
    if ([[(id<All>)[(id<All>)[r notification] request] identifier] isEqualToString:@"one"])
        answered++;
    b();
}

@end

int main(void) {
    @autoreleasepool {
        __block int n = 0;
        NSError *e = nil;
        id d = [C("DCDevice") currentDevice];
        OK(![d isSupported]);
        [d generateTokenWithCompletionHandler:^(NSData *t, NSError *x) {
            OK(!t && [x code] == 1);
            n++;
        }];
        UNTIL(n == 1);
        OK(![C("MLModel") modelWithContentsOfURL:nil error:&e] && e);
        e = nil;
        id c = [[C("CNContactStore") alloc] init];
        OK([C("CNContactStore") authorizationStatusForEntityType:0] == 1 &&
           ![c enumerateContactsWithFetchRequest:nil error:&e usingBlock:nil] && [e code] == 100);
        [c requestAccessForEntityType:0
                    completionHandler:^(BOOL y, NSError *x) {
                        OK(!y && x);
                        n++;
                    }];
        UNTIL(n == 2);
        e = nil;
        OK([[C("SMAppService") mainAppService] status] == 3 &&
           ![[C("SMAppService") mainAppService] registerAndReturnError:&e] && e);
        id v = @"vide";
        OK([[C("AVCaptureDevice") devicesWithMediaType:v] count] == 0 &&
           [C("AVCaptureDevice") authorizationStatusForMediaType:v] == 1 &&
           [C("AVCaptureDevice") authorizationStatusForMediaType:@"soun"] == 0);
        e = nil;
        OK(![C("AVCaptureDeviceInput") deviceInputWithDevice:nil error:&e] && e);
        id s = [[C("AVCaptureSession") alloc] init],
           o = [[C("AVCaptureVideoDataOutput") alloc] init];
        OK([s canAddOutput:o]);
        [s addOutput:o];
        OK([[s outputs] count] == 1);
        [s startRunning];
        OK(![s isRunning]);
        Page *p = [Page new];
        id k = [[C("PHPickerViewController") alloc]
            initWithConfiguration:[[C("PHPickerConfiguration") alloc] init]];
        [k setDelegate:p];
        UNTIL(p->picked == 1);

        id f = [[C("WKWebViewConfiguration") alloc] init];
        OK([f preferences] && [f userContentController]);
        [[f preferences] setValue:[NSNumber numberWithBool:YES] forKey:@"developerExtrasEnabled"];
        NSRect r = {{0, 0}, {400, 300}};
        id w = [[C("WKWebView") alloc] initWithFrame:r configuration:f];
        OK(w && [w configuration] == f);
        OK(![w valueForKey:@"userAgent"]);
        [w setNavigationDelegate:p];
        [w loadRequest:[NSURLRequest
                           requestWithURL:[NSURL URLWithString:@"https://example.org/a"]]];
        UNTIL(p->steps >= 5);
        OK(!strcmp(p->seen, "sxscf") && p->failed == 101 && [[w subviews] count] == 3);

        Page *q0 = [Page new];
        w = [(id)[Ad alloc] initWithFrame:r configuration:f];
        [w setNavigationDelegate:q0];
        [w loadRequest:[NSURLRequest
                           requestWithURL:[NSURL URLWithString:@"https://example.org/ad"]]];
        UNTIL(q0->failed);
        for (int i = 0; i < 5; i++)
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.01, 1);
        STR([NSString stringWithUTF8String:q0->seen], @"sx");
        id j = [[f websiteDataStore] httpCookieStore],
           q = [C("NSHTTPCookie")
               cookieWithProperties:[NSDictionary dictionaryWithObjectsAndKeys:@"n", @"Name", @"v",
                                                                               @"Value", @"x.org",
                                                                               @"Domain", @"/",
                                                                               @"Path", nil]];
        OK(q);
        for (int i = 0; i < 2; i++)
            [j setCookie:q completionHandler:^{ n++; }];
        UNTIL(n == 4);
        [j getAllCookies:^(NSArray *l) {
            OK([l count] == 1 && pthread_main_np());
            n++;
        }];
        UNTIL(n == 5);
        [w evaluateJavaScript:@"1"
            completionHandler:^(id x, NSError *y) {
                OK(!x && y);
                n++;
            }];
        UNTIL(n == 6);

        int have = getenv("NOTES") != 0;
        id z = [C("UNUserNotificationCenter") currentNotificationCenter];
        [z setDelegate:p];
        [z requestAuthorizationWithOptions:4
                         completionHandler:^(BOOL y, NSError *x) {
                             OK(y == have && !x == have);
                             n++;
                         }];
        [z getNotificationSettingsWithCompletionHandler:^(id t) {
            OK([t authorizationStatus] == 1 + have);
            n++;
        }];
        UNTIL(n == 8);
        id m = [[C("UNMutableNotificationContent") alloc] init];
        [m setTitle:@"T"];
        [m setBody:@"<b> & c"];
        id h = [C("UNNotificationRequest") requestWithIdentifier:@"one" content:m trigger:nil];
        [m setTitle:@"changed"];
        STR([(id<All>)[h content] title], @"T");
        [z addNotificationRequest:h
            withCompletionHandler:^(NSError *x) {
                OK(!x == have);
                n++;
            }];
        UNTIL(n == 9);
        if (have) {
            UNTIL(p->answered);
            STR(p->action, @"com.apple.UNNotificationDefaultActionIdentifier");
        }
        printf(bad ? "misc1: %d wrong\n" : "misc1: all right\n", bad);
        return bad != 0;
    }
}
