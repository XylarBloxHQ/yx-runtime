#include "foundation.h"

@interface NSObject (Any)
- (id)initWithProperties:(id)p;
- (NSInteger)code;
@end

@interface NSArray (One)
+ (id)arrayWithObject:(id)o;
@end

@interface NSMutableURLRequest (More)
+ (id)requestWithURL:(NSURL *)u;
- (void)setTimeoutInterval:(double)t;
- (void)setHTTPBodyStream:(id)s;
- (void)setHTTPShouldHandleCookies:(BOOL)b;
@end

@interface NSInputStream : NSObject
@end

@interface NSURLResponse : NSObject
- (id)initWithURL:(NSURL *)u
                 MIMEType:(NSString *)m
    expectedContentLength:(NSInteger)n
         textEncodingName:(NSString *)t;
- (NSURL *)URL;
- (NSString *)MIMEType;
- (NSString *)textEncodingName;
- (long long)expectedContentLength;
- (NSString *)suggestedFilename;
@end

@interface NSHTTPURLResponse : NSURLResponse
- (NSInteger)statusCode;
- (NSDictionary *)allHeaderFields;
- (NSString *)valueForHTTPHeaderField:(NSString *)n;
+ (NSString *)localizedStringForStatusCode:(NSInteger)c;
@end

@interface NSHTTPCookie : NSObject
+ (id)cookieWithProperties:(NSDictionary *)d;
+ (NSArray *)cookiesWithResponseHeaderFields:(NSDictionary *)d forURL:(NSURL *)u;
+ (NSDictionary *)requestHeaderFieldsWithCookies:(NSArray *)a;
- (NSString *)name;
- (NSString *)value;
- (NSString *)domain;
- (NSString *)path;
- (NSDate *)expiresDate;
- (BOOL)isSessionOnly;
- (BOOL)isHTTPOnly;
- (BOOL)isSecure;
@end

@interface NSHTTPCookieStorage : NSObject
+ (id)sharedHTTPCookieStorage;
- (NSArray *)cookies;
- (NSArray *)cookiesForURL:(NSURL *)u;
- (void)setCookie:(NSHTTPCookie *)c;
- (void)deleteCookie:(NSHTTPCookie *)c;
- (void)setCookieAcceptPolicy:(NSUInteger)p;
@end

@interface NSURLSessionConfiguration : NSObject
+ (id)defaultSessionConfiguration;
+ (id)ephemeralSessionConfiguration;
- (void)setHTTPAdditionalHeaders:(NSDictionary *)d;
- (NSHTTPCookieStorage *)HTTPCookieStorage;
- (void)setTimeoutIntervalForRequest:(double)t;
- (void)setTimeoutIntervalForResource:(double)t;
@end

@interface NSURLSessionTask : NSObject
- (void)resume;
- (void)cancel;
- (void)suspend;
- (NSInteger)state;
- (NSUInteger)taskIdentifier;
- (NSURLRequest *)currentRequest;
- (NSURLRequest *)originalRequest;
- (NSURLResponse *)response;
- (NSError *)error;
- (long long)countOfBytesReceived;
- (long long)countOfBytesSent;
@end

typedef void (^Done)(NSData *, NSHTTPURLResponse *, NSError *);
typedef void (^Got)(NSURL *, NSHTTPURLResponse *, NSError *);

@interface NSURLSession : NSObject
+ (id)sharedSession;
+ (id)sessionWithConfiguration:(id)c;
+ (id)sessionWithConfiguration:(id)c delegate:(id)d delegateQueue:(id)q;
- (NSURLSessionTask *)dataTaskWithRequest:(NSURLRequest *)r;
- (NSURLSessionTask *)dataTaskWithRequest:(NSURLRequest *)r completionHandler:(Done)b;
- (NSURLSessionTask *)dataTaskWithURL:(NSURL *)u completionHandler:(Done)b;
- (NSURLSessionTask *)uploadTaskWithRequest:(NSURLRequest *)r
                                   fromData:(NSData *)d
                          completionHandler:(Done)b;
- (NSURLSessionTask *)downloadTaskWithURL:(NSURL *)u completionHandler:(Got)b;
- (NSURLSessionTask *)downloadTaskWithURL:(NSURL *)u;
- (void)finishTasksAndInvalidate;
- (void)invalidateAndCancel;
- (void)getAllTasksWithCompletionHandler:(void (^)(NSArray *))b;
@end

@interface NSURLConnection : NSObject
+ (NSData *)sendSynchronousRequest:(NSURLRequest *)r
                 returningResponse:(NSHTTPURLResponse **)p
                             error:(NSError **)e;
+ (void)sendAsynchronousRequest:(NSURLRequest *)r
                          queue:(id)q
              completionHandler:(void (^)(NSHTTPURLResponse *, NSData *, NSError *))b;
@end

extern NSString *const NSURLErrorDomain;
extern NSString *const NSHTTPCookieName;
extern NSString *const NSHTTPCookieValue;
extern NSString *const NSHTTPCookieDomain;
extern NSString *const NSHTTPCookiePath;
extern NSString *const NSHTTPCookieExpires;
extern NSString *const NSHTTPCookieSecure;
extern NSString *const NSURLErrorFailingURLErrorKey;

int atoi(const char *);
int access(const char *, int);
long read(int, void *, unsigned long);
int close(int);
extern int pthread_main_np(void);
int usleep(unsigned);

id nw_path_monitor_create(void);
void nw_path_monitor_set_update_handler(id, void (^)(id));
void nw_path_monitor_set_queue(id, id);
void nw_path_monitor_start(id);
void nw_path_monitor_cancel(id);
int nw_path_get_status(id);
_Bool nw_path_uses_interface_type(id, int);
id dispatch_queue_create(const char *, id);
CFTypeRef SCDynamicStoreCreate(CFTypeRef, CFTypeRef, void *, void *);
CFTypeRef SCDynamicStoreCopyValue(CFTypeRef, CFTypeRef);
CFTypeRef SCDynamicStoreCopyProxies(CFTypeRef);
CFTypeRef SCNetworkReachabilityCreateWithName(CFTypeRef, const char *);
unsigned char SCNetworkReachabilityGetFlags(CFTypeRef, unsigned *);

static int port, wait_ms = 5000;

static NSURL *at(const char *p) {
    return [NSURL URLWithString:[NSString stringWithFormat:@"http://127.0.0.1:%d%s", port, p]];
}

static NSMutableURLRequest *req(const char *p) {
    return [NSMutableURLRequest requestWithURL:at(p)];
}

static NSString *str(NSData *d) {
    return [[NSString alloc] initWithBytes:[d bytes] length:[d length] encoding:4];
}

#define UNTIL(x)                                                   \
    do {                                                           \
        for (int _i = 0; _i < wait_ms / 10 && !(x); _i++)          \
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.01, 1);    \
        if (!(x)) {                                                \
            bad++;                                                 \
            printf("FAIL line %d: %s never came\n", __LINE__, #x); \
        }                                                          \
    } while (0)

typedef struct {
    __strong NSData *d;
    __strong NSHTTPURLResponse *r;
    __strong NSError *e;
} Reply;

static Reply fetch(NSURLSession *s, NSURLRequest *r) {
    __block Reply a;
    __block int done = 0;
    NSURLSessionTask *t = [s dataTaskWithRequest:r
                               completionHandler:^(NSData *d, NSHTTPURLResponse *p, NSError *e) {
                                   a.d = d;
                                   a.r = p;
                                   a.e = e;
                                   OK(!pthread_main_np());
                                   __atomic_store_n(&done, 1, 5);
                               }];
    [t resume];
    UNTIL(__atomic_load_n(&done, 5));
    return a;
}

@interface Watch : NSObject {
@public
    NSMutableString *log;
    NSMutableData *body;
    NSData *firstChunk;
    int hop, answer, chunks, closed, finished, file, main;
    long long sent;
    NSError *error;
}
@end

@implementation Watch

- (id)init {
    if ((self = [super init])) {
        log = [NSMutableString string];
        body = [NSMutableData data];
        answer = 1;
    }

    return self;
}

- (void)URLSession:(id)s
                          task:(NSURLSessionTask *)t
    willPerformHTTPRedirection:(NSHTTPURLResponse *)r
                    newRequest:(NSURLRequest *)q
             completionHandler:(void (^)(NSURLRequest *))b {
    [log appendFormat:@"%ld>%@ ", [r statusCode], [[q URL] path]];
    b(hop ? nil : q);
}

- (void)URLSession:(id)s
              dataTask:(id)t
    didReceiveResponse:(NSHTTPURLResponse *)r
     completionHandler:(void (^)(NSInteger))b {
    [log appendFormat:@"r%ld ", [r statusCode]];
    main = pthread_main_np();
    b(answer);
}

- (void)URLSession:(id)s dataTask:(id)t didReceiveData:(NSData *)d {
    if (!chunks)
        firstChunk = d;
    chunks++;
    [body appendData:d];
}

- (void)URLSession:(id)s
                        task:(id)t
             didSendBodyData:(long long)n
              totalBytesSent:(long long)a
    totalBytesExpectedToSend:(long long)e {
    sent = a;
}

- (void)URLSession:(id)s downloadTask:(id)t didFinishDownloadingToURL:(NSURL *)u {
    file = access([[u path] UTF8String], 0) == 0;
    [log appendString:@"file "];
}

- (void)URLSession:(id)s task:(id)t didCompleteWithError:(NSError *)e {
    error = e;
    [log appendString:@"done "];
    finished++;
}

- (void)URLSession:(id)s didBecomeInvalidWithError:(NSError *)e {
    closed++;
}

@end

@interface Steps : NSInputStream {
    int left;
    NSUInteger status;
}
@end

@implementation Steps

- (id)init {
    if ((self = [super init]))
        left = 3;
    return self;
}

- (void)open {
    status = 2;
}

- (void)close {
    status = 6;
}

- (NSUInteger)streamStatus {
    return status;
}

- (id)streamError {
    return nil;
}

- (BOOL)hasBytesAvailable {
    return left > 0;
}

- (NSInteger)read:(unsigned char *)b maxLength:(NSUInteger)n {
    if (!left)
        return 0;
    b[0] = '0' + left--;
    return 1;
}

@end

int main(int n, char **v) {
    @autoreleasepool {
        port = atoi(v[1]);
        NSURLSession *s = [NSURLSession sharedSession];
        Reply a = fetch(s, req("/hello"));
        OK([a.r statusCode] == 200 && !a.e);
        STR(str(a.d), @"hello");
        STR([a.r MIMEType], @"text/plain");
        STR([a.r textEncodingName], @"utf-8");
        OK([a.r expectedContentLength] == 5);
        STR([a.r valueForHTTPHeaderField:@"X-SMALL"], @"yes");
        STR([[a.r URL] path], @"/hello");
        STR([[a.r allHeaderFields] objectForKey:@"X-Small"], @"yes");
        NSMutableURLRequest *r = req("/echo");
        [r setValue:@"Own/1.0" forHTTPHeaderField:@"User-Agent"];
        [r setValue:@"v" forHTTPHeaderField:@"x-oWn"];
        a = fetch(s, r);
        STR(str(a.d), ([NSString stringWithFormat:@"GET /echo HTTP/1.1\r\n"
                                                   "Host: 127.0.0.1:%d\r\n"
                                                   "User-Agent: Own/1.0\r\n"
                                                   "x-oWn: v\r\n"
                                                   "\r\n",
                                                  port]));
        r = req("/echo");
        [r setHTTPMethod:@"POST"];
        [r setValue:@"application/json" forHTTPHeaderField:@"Content-Type"];
        [r setHTTPBody:[NSData dataWithBytes:"{}" length:2]];
        a = fetch(s, r);
        STR(str(a.d), ([NSString stringWithFormat:@"POST /echo HTTP/1.1\r\n"
                                                   "Host: 127.0.0.1:%d\r\n"
                                                   "Content-Type: application/json\r\n"
                                                   "Content-Length: 2\r\n"
                                                   "\r\n"
                                                   "{}",
                                                  port]));
        a = fetch(s, req("/status?404"));
        OK([a.r statusCode] == 404 && !a.e);
        r = req("/gzip");
        [r setValue:@"gzip" forHTTPHeaderField:@"Accept-Encoding"];
        STR(str(fetch(s, r).d), @"hello");
        a = fetch(s, req("/big?3000000"));
        OK([a.d length] == 3000000 && ((unsigned char *)[a.d bytes])[2999999] == 2999999 % 251);

        r = req("/slow?3000");
        [r setTimeoutInterval:0.3];
        a = fetch(s, r);
        OK([a.e code] == -1001 && !a.d && !a.r);
        STR([a.e domain], NSURLErrorDomain);
        OK([[a.e userInfo] objectForKey:NSURLErrorFailingURLErrorKey] != nil);
        a = fetch(s, req("/drop"));
        OK([a.e code] == -1005);
        a = fetch(
            s, [NSMutableURLRequest requestWithURL:[NSURL URLWithString:@"http://127.0.0.1:1/"]]);
        OK([a.e code] == -1004);
        a = fetch(s, [NSMutableURLRequest requestWithURL:[NSURL URLWithString:@"gopher://x/"]]);
        OK([a.e code] == -1002);
        __block int stop = 0;
        NSURLSessionTask *t =
            [s dataTaskWithRequest:req("/slow?3000")
                 completionHandler:^(NSData *d, NSHTTPURLResponse *p, NSError *e) {
                     OK([e code] == -999);
                     stop = 1;
                 }];
        OK([t state] == 1);
        [t resume];
        OK([t state] == 0);
        usleep(50000);
        [t cancel];
        UNTIL(stop);
        UNTIL([t state] == 3);
        OK([[t error] code] == -999);

        NSHTTPCookieStorage *j = [NSHTTPCookieStorage sharedHTTPCookieStorage];
        fetch(s, req("/set"));
        OK([[j cookies] count] == 3);
        OK([[j cookiesForURL:at("/x")] count] == 2 && [[j cookiesForURL:at("/deep/x")] count] == 3);
        STR(str(fetch(s, req("/echo")).d), ([NSString stringWithFormat:@"GET /echo HTTP/1.1\r\n"
                                                                        "Host: 127.0.0.1:%d\r\n"
                                                                        "Cookie: a=1; b=2\r\n"
                                                                        "\r\n",
                                                                       port]));
        r = req("/echo");
        [r setHTTPShouldHandleCookies:NO];
        OK([str(fetch(s, r).d) rangeOfString:@"Cookie"].location == NSNotFound);
        for (NSHTTPCookie *c in [j cookies])
            if ([[c name] isEqualToString:@"b"]) {
                OK([c isHTTPOnly] && [c isSessionOnly]);
                [j deleteCookie:c];
            }
        OK([[j cookies] count] == 2);
        NSHTTPCookie *c = [NSHTTPCookie
            cookieWithProperties:[NSDictionary dictionaryWithObjectsAndKeys:
                                                   @"tok", NSHTTPCookieName, @"val",
                                                   NSHTTPCookieValue, @".example.org",
                                                   NSHTTPCookieDomain, @"/", NSHTTPCookiePath,
                                                   @"TRUE", NSHTTPCookieSecure,
                                                   [NSDate dateWithTimeIntervalSinceNow:1000],
                                                   NSHTTPCookieExpires, nil]];
        OK(c && [c isSecure] && ![c isSessionOnly]);
        STR([c domain], @".example.org");
        [j setCookie:c];
        OK([[j cookiesForURL:[NSURL URLWithString:@"https://www.example.org/"]] count] == 1);
        OK([[j cookiesForURL:[NSURL URLWithString:@"http://www.example.org/"]] count] == 0);
        OK(![NSHTTPCookie cookieWithProperties:[NSDictionary dictionary]]);
        STR([[NSHTTPCookie requestHeaderFieldsWithCookies:[NSArray arrayWithObject:c]]
                objectForKey:@"Cookie"],
            @"tok=val");

        a = fetch(s, req("/to?/hello"));
        STR(str(a.d), @"hello");
        STR([[a.r URL] path], @"/hello");
        r = req("/to303?/echo");
        [r setHTTPMethod:@"POST"];
        [r setHTTPBody:[NSData dataWithBytes:"xy" length:2]];
        OK([str(fetch(s, r).d) hasPrefix:@"GET /echo"]);
        r = req("/to307?/echo");
        [r setHTTPMethod:@"POST"];
        [r setHTTPBody:[NSData dataWithBytes:"xy" length:2]];
        NSString *e = str(fetch(s, r).d);
        OK([e hasPrefix:@"POST /echo"] && [e hasSuffix:@"xy"]);

        Watch *w = [Watch new];
        NSURLSession *q = [NSURLSession
            sessionWithConfiguration:[NSURLSessionConfiguration ephemeralSessionConfiguration]
                            delegate:w
                       delegateQueue:[NSOperationQueue mainQueue]];
        [[q dataTaskWithRequest:req("/to?/drip?4")] resume];
        UNTIL(w->finished);
        STR(w->log, @"302>/drip r200 done ");
        STR(str(w->body), @"0123");
        OK(w->chunks == 4 && w->main && !w->error);
        STR(str(w->firstChunk), @"0");
        w->hop = 1;
        [w->log setString:@""];
        [[q dataTaskWithRequest:req("/to?/hello")] resume];
        UNTIL(w->finished == 2);
        STR(w->log, @"302>/hello r302 done ");
        w->answer = 0;
        [[q dataTaskWithRequest:req("/hello")] resume];
        UNTIL(w->finished == 3);
        OK([w->error code] == -999);
        w->answer = 1;
        [w->log setString:@""];
        [[q downloadTaskWithURL:at("/big?100000")] resume];
        UNTIL(w->finished == 4);
        STR(w->log, @"file done ");
        OK(w->file && !w->error);
        r = req("/echo");
        [r setHTTPMethod:@"PUT"];
        [w->body setLength:0];
        NSMutableData *big = [NSMutableData dataWithLength:500000];
        [r setHTTPBody:big];
        [[q dataTaskWithRequest:r] resume];
        UNTIL(w->finished == 5);
        OK(w->sent == 500000 && [w->body length] > 500000);
        __block int tasks = -1;
        NSURLSessionTask *slow = [q dataTaskWithRequest:req("/slow?300")];
        [slow resume];
        [q getAllTasksWithCompletionHandler:^(NSArray *l) { tasks = [l count]; }];
        UNTIL(tasks >= 0);
        OK(tasks == 1);
        [q finishTasksAndInvalidate];
        UNTIL(w->closed);
        OK(w->finished == 6 && !w->error);
        __block NSString *where = nil;
        __block NSUInteger size = 0;
        __block int got = 0;
        [[s downloadTaskWithURL:at("/big?1000")
              completionHandler:^(NSURL *u, NSHTTPURLResponse *p, NSError *x) {
                  where = [u path];
                  size = [[NSData dataWithContentsOfFile:where] length];
                  got = 1;
              }] resume];
        UNTIL(got);
        OK(size == 1000);
        usleep(20000);
        OK(access([where UTF8String], 0) != 0);
        got = 0;
        r = req("/echo");
        [r setHTTPMethod:@"POST"];
        [[s uploadTaskWithRequest:r
                         fromData:[NSData dataWithBytes:"up" length:2]
                completionHandler:^(NSData *d, NSHTTPURLResponse *p, NSError *x) {
                    OK([str(d) hasSuffix:@"up"]);
                    got = 1;
                }] resume];
        UNTIL(got);
        NSURLSessionConfiguration *f = [NSURLSessionConfiguration defaultSessionConfiguration];
        [f setHTTPAdditionalHeaders:[NSDictionary dictionaryWithObject:@"yes" forKey:@"X-Add"]];
        [f setTimeoutIntervalForRequest:0.2];
        NSURLSession *g = [NSURLSession sessionWithConfiguration:f];
        OK([str(fetch(g, req("/echo")).d) rangeOfString:@"X-Add: yes\r\n"].location != NSNotFound);

        NSHTTPURLResponse *p = nil;
        NSError *x = nil;
        r = req("/echo");
        [r setHTTPMethod:@"POST"];
        [r setHTTPShouldHandleCookies:NO];
        [r setValue:@"3" forHTTPHeaderField:@"Content-Length"];
        [r setHTTPBodyStream:[Steps new]];
        NSData *d = [NSURLConnection sendSynchronousRequest:r returningResponse:&p error:&x];
        OK([p statusCode] == 200 && !x);
        STR(str(d), ([NSString stringWithFormat:@"POST /echo HTTP/1.1\r\n"
                                                 "Host: 127.0.0.1:%d\r\n"
                                                 "Content-Length: 3\r\n"
                                                 "\r\n"
                                                 "321",
                                                port]));
        d = [NSURLConnection sendSynchronousRequest:req("/drop") returningResponse:&p error:&x];
        OK(!d && [x code] == -1005);
        got = 0;
        [NSURLConnection sendAsynchronousRequest:req("/hello")
                                           queue:[NSOperationQueue mainQueue]
                               completionHandler:^(NSHTTPURLResponse *p, NSData *d, NSError *x) {
                                   OK([d length] == 5 && pthread_main_np());
                                   got = 1;
                               }];
        UNTIL(got);
        STR([NSHTTPURLResponse localizedStringForStatusCode:404], @"not found");
        NSURLResponse *o = [[NSURLResponse alloc] initWithURL:at("/dir/pic.png")
                                                     MIMEType:@"image/png"
                                        expectedContentLength:7
                                             textEncodingName:nil];
        STR([o suggestedFilename], @"pic.png");

        __block int told = 0, status = 0, wire = 0;
        id m = nw_path_monitor_create();
        nw_path_monitor_set_queue(m, dispatch_queue_create("net", nil));
        nw_path_monitor_set_update_handler(m, ^(id path) {
            status = nw_path_get_status(path);
            wire = nw_path_uses_interface_type(path, 1) * 2 + nw_path_uses_interface_type(path, 2);
            told++;
        });

        nw_path_monitor_start(m);
        UNTIL(told);
        usleep(200000);
        OK(told == 1);
        nw_path_monitor_cancel(m);
        CFTypeRef st = SCDynamicStoreCreate(0, (__bridge CFTypeRef) @"t", 0, 0);
        NSDictionary *ip = (__bridge id)SCDynamicStoreCopyValue(
            st, (__bridge CFTypeRef) @"State:/Network/Global/IPv4");
        unsigned flags = 0;
        OK(SCNetworkReachabilityGetFlags(SCNetworkReachabilityCreateWithName(0, "example.com"),
                                         &flags));
        OK((status == 1) == (ip != nil));
        printf("path %d, wifi/wire %d, primary %s, reachable %x, proxies %lu\n", status, wire,
               [[[ip objectForKey:@"PrimaryInterface"] description] UTF8String], flags,
               [(__bridge NSDictionary *)SCDynamicStoreCopyProxies(st) count]);
        printf(bad ? "net2: %d wrong\n" : "net2: all right\n", bad);
        return bad != 0;
    }
}
