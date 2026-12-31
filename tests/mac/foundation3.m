#include "foundation.h"

static void spin(double s, BOOL (^done)(void)) {
    double end = CFAbsoluteTimeGetCurrent() + s;
    while (!done() && CFAbsoluteTimeGetCurrent() < end)
        CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, 1);
}

static void dates(void) {
    NSDate *d = [NSDate dateWithTimeIntervalSince1970:1700000000.25];
    STR([d description], @"2023-11-14 22:13:20 +0000");
    NSDateFormatter *f = [NSDateFormatter new];
    [f setTimeZone:[NSTimeZone timeZoneWithName:@"America/New_York"]];
    [f setDateFormat:@"yyyy-MM-dd'T'HH:mm:ss.SSSZ EEE MMM h a z 'o''clock' ZZZZZ"];
    STR([f stringFromDate:d], @"2023-11-14T17:13:20.250-0500 Tue Nov 5 PM EST o'clock -05:00");
    [f setDateFormat:@"yyyy-MM-dd HH:mm"];
    OK([[f dateFromString:@"2030-07-04 12:00"] timeIntervalSince1970] == 1909411200 &&
       [[f dateFromString:@"2030-01-04 12:00"] timeIntervalSince1970] == 1893776400);
    OK([f dateFromString:@"2030-13-04 12:00"] == nil && [f dateFromString:@"nonsense"] == nil);
    [f setDateFormat:@"EEE, dd MMM yyyy HH:mm:ss zzz"];
    OK([[f dateFromString:@"Tue, 14 Nov 2023 22:13:20 GMT"] timeIntervalSince1970] == 1700000000);
    [f setDateFormat:@"yyyyMMddHHmmss"];
    OK([[f dateFromString:@"20231114171320"] timeIntervalSince1970] == 1700000000);
    f = [NSDateFormatter new];
    [f setTimeZone:[NSTimeZone timeZoneForSecondsFromGMT:0]];
    [f setDateStyle:2];
    [f setTimeStyle:1];
    STR([f stringFromDate:d], @"Nov 14, 2023, 10:13 PM");
    STR([[NSISO8601DateFormatter new] stringFromDate:d], @"2023-11-14T22:13:20Z");
    OK([[[NSISO8601DateFormatter new] dateFromString:@"2023-11-14T23:13:20+01:00"]
           timeIntervalSince1970] == 1700000000);
    NSTimeZone *b = [NSTimeZone timeZoneWithName:@"Europe/Berlin"];
    OK([b secondsFromGMTForDate:[NSDate dateWithTimeIntervalSince1970:2540000000.]] == 7200 &&
       [b secondsFromGMTForDate:[NSDate dateWithTimeIntervalSince1970:2524608000.]] == 3600);
    STR([b abbreviationForDate:d], @"CET");
    OK([NSTimeZone timeZoneWithName:@"No/Where"] == nil);
    NSCalendar *c = [NSCalendar calendarWithIdentifier:@"gregorian"];
    [c setTimeZone:b];
    NSDateComponents *p = [c components:4 | 8 | 16 | 32 | 512 fromDate:d];
    OK(p.year == 2023 && p.month == 11 && p.day == 14 && p.hour == 23 && p.weekday == 3 &&
       p.minute == NSNotFound);
    p = [NSDateComponents new];
    p.year = 2024;
    p.month = 1;
    p.day = 31;
    NSDate *x = [c dateFromComponents:p];
    OK([x timeIntervalSince1970] == 1706655600);
    OK([[c dateByAddingUnit:8 value:1 toDate:x options:0] timeIntervalSince1970] == 1709161200);
    p = [c components:4 | 8 | 16
             fromDate:x
               toDate:[c dateByAddingUnit:16 value:40 toDate:x options:0]
              options:0];
    OK(p.year == 0 && p.month == 1 && p.day == 11);
    OK([[c startOfDayForDate:d] timeIntervalSince1970] == 1699916400);
    NSNumberFormatter *n = [NSNumberFormatter new];
    [n setNumberStyle:1];
    STR([n stringFromNumber:@1234567.891], @"1,234,567.891");
    [n setMaximumFractionDigits:0];
    STR([n stringFromNumber:@(-2.5)], @"-2");
    OK([[n numberFromString:@"1,234"] intValue] == 1234);
    OK([[[NSLocale localeWithLocaleIdentifier:@"de_DE"] objectForKey:NSLocaleCountryCode]
           isEqual:@"DE"] &&
       [[[NSLocale currentLocale] localeIdentifier] length] > 1);
    OK([[NSDate distantFuture] compare:d] == 1);
}

static void urls(void) {
    NSURL *u =
        [NSURL URLWithString:@"https://me:pw@www.roblox.com:8443/games/1%202/x.html?a=1&b=%20#top"];
    STR([u scheme], @"https");
    STR([u host], @"www.roblox.com");
    OK([[u port] intValue] == 8443);
    STR([u path], @"/games/1 2/x.html");
    STR([u query], @"a=1&b=%20");
    STR([u fragment], @"top");
    STR([u user], @"me");
    STR([u lastPathComponent], @"x.html");
    STR([[u URLByDeletingLastPathComponent] absoluteString],
        @"https://me:pw@www.roblox.com:8443/games/1%202/?a=1&b=%20#top");
    NSURL *b = [NSURL URLWithString:@"http://a/b/c/d;p?q"];
    const char *t[][2] = {
        {"g", "http://a/b/c/g"}, {"./g/", "http://a/b/c/g/"},  {"/g", "http://a/g"},
        {"//g", "http://g"},     {"?y", "http://a/b/c/d;p?y"}, {"#s", "http://a/b/c/d;p?q#s"},
        {"..", "http://a/b/"},   {"../../../g", "http://a/g"}, {"g;x=1/../y", "http://a/b/c/y"}};
    for (int i = 0; i < 9; i++)
        STR([[NSURL URLWithString:[NSString stringWithUTF8String:t[i][0]]
                    relativeToURL:b] absoluteString],
            [NSString stringWithUTF8String:t[i][1]]);
    STR([[NSURL URLWithString:@"https://x.y/a b?q=é"] absoluteString],
        @"https://x.y/a%20b?q=%C3%A9");
    OK([NSURL URLWithString:@""] == nil && [NSURL URLWithString:nil] == nil &&
       [NSURL URLWithString:@"http://a:b/"] == nil);
    NSURL *f = [NSURL fileURLWithPath:@"/tmp"];
    STR([f absoluteString], @"file:///tmp/");
    STR([f path], @"/tmp");
    STR([[f URLByAppendingPathComponent:@"a ü.txt"] absoluteString], @"file:///tmp/a%20%C3%BC.txt");
    STR([[f URLByAppendingPathComponent:@"a ü.txt"] path], @"/tmp/a ü.txt");
    OK([f isFileURL] && [[NSURL URLWithString:@"roblox-player:1+launchmode:play"] host] == nil);
    STR([[NSURL URLWithString:@"roblox-player:1+launchmode:play"] scheme], @"roblox-player");
    NSURLComponents *c = [NSURLComponents componentsWithString:@"https://h/p?x=1&y=a%26b"];
    OK([[c queryItems] count] == 2);
    STR([[c queryItems][1] value], @"a&b");
    [c setQueryItems:@[
        [NSURLQueryItem queryItemWithName:@"k" value:@"v w&"],
        [NSURLQueryItem queryItemWithName:@"z" value:nil]
    ]];
    STR([[c URL] absoluteString], @"https://h/p?k=v%20w%26&z");
    NSMutableURLRequest *r = [NSMutableURLRequest requestWithURL:u];
    [r setHTTPMethod:@"POST"];
    [r setValue:@"text/plain" forHTTPHeaderField:@"content-Type"];
    [r setValue:@"text/html" forHTTPHeaderField:@"Content-type"];
    [r addValue:@"a" forHTTPHeaderField:@"X"];
    [r addValue:@"b" forHTTPHeaderField:@"x"];
    [r setHTTPBody:[@"body" dataUsingEncoding:4]];
    NSURLRequest *q = [r copy];
    [r setHTTPMethod:@"PUT"];
    STR([q HTTPMethod], @"POST");
    STR([q valueForHTTPHeaderField:@"CONTENT-TYPE"], @"text/html");
    OK([[q allHTTPHeaderFields] count] == 2);
    STR([q allHTTPHeaderFields][@"X"], @"a,b");
    OK([[q HTTPBody] length] == 4 && [q timeoutInterval] == 60);
    OK([[[NSURLRequest requestWithURL:u] HTTPMethod] isEqual:@"GET"]);
}

static int gone;

@interface Work : NSObject {
@public
    int n;
    BOOL main;
    id got;
}
@property(copy) NSString *title;
@property int size;
@property double ratio;
@property(nonatomic) NSRect box;
@property(nonatomic) NSRange span;
@property(retain) Work *next;
@property(nonatomic) BOOL on;
- (void)run:(id)x;
- (void)loop:(id)x;
- (void)note:(NSNotification *)x;
@end

static NSMutableString *seen;

@implementation Work

- (void)run:(id)x {
    n++;
    main = [NSThread isMainThread];
    got = x;
}

- (void)loop:(id)x {
    [[NSRunLoop currentRunLoop] addPort:[NSPort port] forMode:NSDefaultRunLoopMode];
    CFRunLoopRun();
    n = 100;
}

- (void)halt:(id)x {
    CFRunLoopStop(CFRunLoopGetCurrent());
}

- (void)note:(NSNotification *)x {
    n++;
    got = [x userInfo];
}

- (void)dealloc {
    gone++;
}

+ (id)keyPathsForValuesAffectingArea {
    return [NSSet setWithObjects:@"ratio", nil];
}

- (double)area {
    return self.ratio * 2;
}

- (void)observeValueForKeyPath:(NSString *)k
                      ofObject:(id)o
                        change:(NSDictionary *)c
                       context:(void *)x {
    [seen appendFormat:@"%@:%@>%@;", k, c[@"old"], c[@"new"]];
}

@end

@interface Slow : NSOperation {
    BOOL done, busy;
}
@end

@implementation Slow

- (BOOL)isConcurrent {
    return YES;
}

- (BOOL)isFinished {
    return done;
}

- (BOOL)isExecuting {
    return busy;
}

- (void)start {
    busy = YES;
    dispatch_after(dispatch_time(0, 10000000), dispatch_get_global_queue(0, 0), ^{
        [self willChangeValueForKey:@"isFinished"];
        done = YES;
        [self didChangeValueForKey:@"isFinished"];
    });
}

@end

@interface Bare : NSObject {
@public
    id _thing;
    __weak id far;
    short small;
    float _ratio;
    BOOL _isOpen;
    NSRect box;
    int last;
}
@end

@implementation Bare

- (instancetype)init {
    self = [super init];
    last = 9;
    return self;
}

@end

static void threads(void) {
    Work *w = [Work new];
    [NSThread detachNewThreadSelector:@selector(run:) toTarget:w withObject:@"x"];
    spin(2, ^BOOL { return w->n == 1; });
    OK(w->n == 1 && !w->main && [w->got isEqual:@"x"]);
    [w performSelectorInBackground:@selector(run:) withObject:nil];
    spin(2, ^BOOL { return w->n == 2; });
    OK(w->n == 2);
    NSThread *t = [[NSThread alloc] initWithTarget:w selector:@selector(loop:) object:nil];
    [t setName:@"worker"];
    [t start];
    Work *v = [Work new];
    [v performSelector:@selector(run:) onThread:t withObject:@"y" waitUntilDone:YES];
    OK(v->n == 1 && !v->main);
    [v performSelector:@selector(halt:) onThread:t withObject:nil waitUntilDone:YES];
    spin(2, ^BOOL { return [t isFinished]; });
    OK([t isFinished] && w->n == 100);
    OK([NSThread currentThread] == [NSThread mainThread]);
    [[NSThread currentThread] threadDictionary][@"a"] = @1;
    OK([[[NSThread currentThread] threadDictionary] count] == 1);
    __block int ex = 0;
    NSThread *e = [[NSThread alloc] initWithBlock:^{
        ex = 1;
        [NSThread exit];
        ex = 2;
    }];
    [e start];
    spin(2, ^BOOL { return [e isFinished]; });
    OK(ex == 1 && [e isFinished]);
    NSLock *l = [NSLock new];
    __block int sum = 0;
    NSOperationQueue *q = [NSOperationQueue new];
    for (int i = 0; i < 2000; i++)
        [q addOperationWithBlock:^{
            [l lock];
            sum++;
            [l unlock];
        }];
    [q waitUntilAllOperationsAreFinished];
    OK(sum == 2000 && [q operationCount] == 0);
    OK([l tryLock] && ![l tryLock]);
    double s = CFAbsoluteTimeGetCurrent();
    OK(![l lockBeforeDate:[NSDate dateWithTimeIntervalSinceNow:0.03]] &&
       CFAbsoluteTimeGetCurrent() - s > 0.025);
    [l unlock];
    NSRecursiveLock *r = [NSRecursiveLock new];
    [r lock];
    [r lock];
    [r unlock];
    [r unlock];
    NSCondition *c = [NSCondition new];
    __block BOOL ready = NO;
    [[[NSThread alloc] initWithBlock:^{
        usleep(20000);
        [c lock];
        ready = YES;
        [c signal];
        [c unlock];
    }] start];
    [c lock];
    while (!ready)
        [c wait];
    [c unlock];
    [c lock];
    OK(![c waitUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.01]]);
    [c unlock];
    NSConditionLock *k = [[NSConditionLock alloc] initWithCondition:0];
    [[[NSThread alloc] initWithBlock:^{
        [k lock];
        usleep(10000);
        [k unlockWithCondition:7];
    }] start];
    [k lockWhenCondition:7];
    [k unlock];
    NSMutableString *order = [NSMutableString string];
    NSOperation *a = [NSBlockOperation blockOperationWithBlock:^{
        usleep(20000);
        [order appendString:@"a"];
    }],
                *b = [NSBlockOperation blockOperationWithBlock:^{ [order appendString:@"b"]; }];
    __block int comp = 0;
    [b addDependency:a];
    [b setCompletionBlock:^{ comp = 1; }];
    [q addOperations:@[ b, a ] waitUntilFinished:YES];
    STR(order, @"ab");
    spin(1, ^BOOL { return comp; });
    OK(comp);
    [q setMaxConcurrentOperationCount:1];
    Slow *o = [Slow new];
    [q addOperation:o];
    [q addOperationWithBlock:^{ [order appendString:[o isFinished] ? @"c" : @"!"]; }];
    [q waitUntilAllOperationsAreFinished];
    STR(order, @"abc");
    [q setSuspended:YES];
    __block int never = 0;
    [q addOperationWithBlock:^{ never = 1; }];
    [q cancelAllOperations];
    [q setSuspended:NO];
    [q waitUntilAllOperationsAreFinished];
    OK(!never);
    __block BOOL onmain = NO;
    [q addOperationWithBlock:^{
        [[NSOperationQueue mainQueue] addOperationWithBlock:^{ onmain = [NSThread isMainThread]; }];
    }];
    spin(2, ^BOOL { return onmain; });
    OK(onmain);
}

static int cf;

static void heard(CFTypeRef c, void *w, CFTypeRef n, const void *o, CFTypeRef u) {
    cf++;
}

extern CFTypeRef CFNotificationCenterGetLocalCenter(void);
extern void CFNotificationCenterAddObserver(CFTypeRef, const void *,
                                            void (*)(CFTypeRef, void *, CFTypeRef, const void *,
                                                     CFTypeRef),
                                            CFTypeRef, const void *, long);
extern void CFNotificationCenterRemoveEveryObserver(CFTypeRef, const void *);

static void notes(void) {
    NSNotificationCenter *c = [NSNotificationCenter defaultCenter];
    int before = gone;
    @autoreleasepool {
        Work *w = [Work new];
        [c addObserver:w selector:@selector(note:) name:@"N" object:nil];
        [c addObserver:w selector:@selector(note:) name:@"N" object:@"only"];
        [c postNotificationName:@"N" object:nil userInfo:@{@"k" : @1}];
        OK(w->n == 1 && [w->got[@"k"] intValue] == 1);
        [c postNotificationName:@"N" object:@"only"];
        OK(w->n == 3);
        [c postNotificationName:@"M" object:nil];
        OK(w->n == 3);
        w = nil;
    }

    OK(gone == before + 1);
    [c postNotificationName:@"N" object:nil];
    __block int n = 0;
    id t = [c addObserverForName:@"N"
                          object:nil
                           queue:nil
                      usingBlock:^(NSNotification *x) { n++; }];
    CFNotificationCenterAddObserver(CFNotificationCenterGetLocalCenter(), &cf, heard,
                                    (__bridge CFTypeRef) @"N", 0, 4);
    [c postNotificationName:@"N" object:nil];
    OK(n == 1 && cf == 1);
    [c removeObserver:t];
    CFNotificationCenterRemoveEveryObserver(CFNotificationCenterGetLocalCenter(), &cf);
    [c postNotificationName:@"N" object:nil];
    OK(n == 1 && cf == 1);

    NSOperationQueue *mq = [NSOperationQueue mainQueue], *bg = [NSOperationQueue new];
    [bg setMaxConcurrentOperationCount:1];
    __block int m = 0, right = 0, after = 0;
    t = [c addObserverForName:@"Q"
                       object:nil
                        queue:mq
                   usingBlock:^(NSNotification *x) {
                       m++;
                       right += [NSThread isMainThread] && [NSOperationQueue currentQueue] == mq;
                   }];
    [c postNotificationName:@"Q" object:nil];
    OK(m == 1 && right == 1);
    [bg addOperationWithBlock:^{
        [c postNotificationName:@"Q" object:nil];
        after = m;
    }];
    spin(2, ^BOOL { return after; });
    OK(after == 2 && right == 2);
    [c removeObserver:t];
    t = [c addObserverForName:@"Q"
                       object:nil
                        queue:bg
                   usingBlock:^(NSNotification *x) {
                       m++;
                       right += [NSOperationQueue currentQueue] == bg;
                   }];
    after = 0;
    [bg addOperationWithBlock:^{
        [c postNotificationName:@"Q" object:nil];
        after = m;
    }];
    spin(2, ^BOOL { return after; });
    OK(after == 3);
    [c postNotificationName:@"Q" object:nil];
    OK(m == 4 && right == 4);
    [c removeObserver:t];
}

static void keys(void) {
    Bare *b = [Bare new];
    @autoreleasepool {
        NSObject *x = [NSObject new];
        [b setValue:x forKey:@"thing"];
        [b setValue:x forKey:@"far"];
        OK(b->_thing == x && b->far == x && [b valueForKey:@"far"] == x);
        [b setValue:@-7 forKey:@"small"];
        [b setValue:@2.5 forKey:@"ratio"];
        [b setValue:@YES forKey:@"open"];
        [b setValue:[NSValue valueWithRect:(NSRect){{1, 2}, {3, 4}}] forKey:@"box"];
        OK(b->small == -7 && b->_ratio == 2.5f && b->_isOpen && b->box.s.w == 3 && b->last == 9);
        OK([[b valueForKey:@"small"] intValue] == -7 && [[b valueForKey:@"open"] boolValue] &&
           [(NSValue *)[b valueForKey:@"box"] rectValue].s.h == 4 &&
           [[b valueForKey:@"last"] intValue] == 9);
        seen = [NSMutableString string];
        Work *o = [Work new];
        [b addObserver:o forKeyPath:@"small" options:3 context:0];
        [b setValue:@8 forKey:@"small"];
        STR(seen, @"small:-7>8;");
        [b removeObserver:o forKeyPath:@"small"];
        [b setValue:nil forKey:@"thing"];
        x = nil;
        int none = 0;
        @try {
            [b valueForKey:@"nothing"];
        } @catch (id e) {
            none = 1;
        }
        OK(none);
    }

    OK(b->_thing == nil && [b valueForKey:@"far"] == nil);
    Work *w = [Work new];
    [w setValue:@"hi" forKey:@"title"];
    [w setValue:@7 forKey:@"size"];
    [w setValue:@2.5 forKey:@"ratio"];
    [w setValue:[NSValue valueWithRect:(NSRect){{1, 2}, {3, 4}}] forKey:@"box"];
    STR(w.title, @"hi");
    OK(w.size == 7 && w.ratio == 2.5 && w.box.s.h == 4);
    STR([w valueForKey:@"title"], @"hi");
    OK([[w valueForKey:@"size"] intValue] == 7 && [[w valueForKey:@"box"] rectValue].s.w == 3);
    w.next = [Work new];
    [w setValue:@"in" forKeyPath:@"next.title"];
    STR([w valueForKeyPath:@"next.title"], @"in");
    OK([[(@[ @1, @2, @6 ]) valueForKeyPath:@"@avg.self"] intValue] == 3 &&
       [[(@[ @"a", @"bcd" ]) valueForKeyPath:@"@max.length"] intValue] == 3);
    seen = [NSMutableString string];
    Work *o = [Work new];
    [w addObserver:o forKeyPath:@"title" options:3 context:0];
    w.title = @"new";
    [w setValue:@"kvc" forKey:@"title"];
    [w addObserver:o forKeyPath:@"ratio" options:1 context:0];
    w.ratio = 4;
    [w addObserver:o forKeyPath:@"box" options:1 context:0];
    w.box = (NSRect){{9, 0}, {0, 8}};
    OK(w.box.o.x == 9 && w.box.s.h == 8);
    [w removeObserver:o forKeyPath:@"box"];
    [w removeObserver:o forKeyPath:@"title"];
    w.title = @"quiet";
    STR(seen, @"title:hi>new;title:new>kvc;ratio:(null)>4;box:(null)>{length = 32, bytes = "
              @"0x0000000000002240000000000000000000000000000000000000000000002040};");
    [seen setString:@""];
    [w removeObserver:o forKeyPath:@"ratio"];
    [w addObserver:o forKeyPath:@"area" options:1 context:0];
    w.ratio = 5;
    [w removeObserver:o forKeyPath:@"area"];
    [w addObserver:o forKeyPath:@"next.title" options:3 context:0];
    w.next.title = @"1";
    Work *z = [Work new];
    z.title = @"2";
    w.next = z;
    z.title = @"3";
    [w removeObserver:o forKeyPath:@"next.title"];
    z.title = @"4";
    STR(seen, @"area:(null)>10;next.title:in>1;next.title:1>2;next.title:2>3;");
    Work *other = [Work new];
    other.title = @"free";
    STR(other.title, @"free");
    int g = gone;
    @autoreleasepool {
        Work *y = [Work new];
        [y addObserver:o forKeyPath:@"on" options:1 context:0];
        y.on = YES;
        y = nil;
    }

    OK(gone == g + 1);
    NSArray *s =
        [@[ @{@"n" : @2,
              @"m" : @"b"},
            @{@"n" : @1,
              @"m" : @"z"},
            @{@"n" : @2,
              @"m" : @"a"} ]
            sortedArrayUsingDescriptors:@[
                [NSSortDescriptor sortDescriptorWithKey:@"n" ascending:NO],
                [NSSortDescriptor sortDescriptorWithKey:@"m" ascending:YES]
            ]];
    STR([[s valueForKey:@"m"] componentsJoinedByString:@""], @"abz");
}

int main(void) {
    void (*all[])(void) = {dates, urls, threads, notes, keys};
    for (int i = 0; i < 5; i++)
        @autoreleasepool {
            all[i]();
        }
    printf(bad ? "foundation3: %d problems\n" : "foundation3 ok\n", bad);
    return bad ? 1 : 0;
}
