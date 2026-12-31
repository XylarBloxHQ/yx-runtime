#include "foundation.h"

typedef struct {
    double x, y, w, h;
} R;

typedef struct {
    double x, y;
} P;

extern R NSInsetRect(R, double, double);
extern BOOL NSPointInRect(P, R);

extern const R NSZeroRect;

@interface NSCoder : NSObject
- (void)encodeObject:(id)o forKey:(NSString *)k;
- (id)decodeObjectForKey:(NSString *)k;
- (id)decodeObjectOfClass:(Class)c forKey:(NSString *)k;
- (void)encodeInt:(int)i forKey:(NSString *)k;
- (int)decodeIntForKey:(NSString *)k;
- (void)encodeBool:(BOOL)i forKey:(NSString *)k;
- (BOOL)decodeBoolForKey:(NSString *)k;
- (void)encodeFloat:(float)i forKey:(NSString *)k;
- (float)decodeFloatForKey:(NSString *)k;
@end

@interface NSKeyedArchiver : NSCoder
+ (NSData *)archivedDataWithRootObject:(id)o
                 requiringSecureCoding:(BOOL)b
                                 error:(NSError *__autoreleasing *)e;
@end

@interface NSKeyedUnarchiver : NSCoder
+ (id)unarchivedObjectOfClass:(Class)c fromData:(NSData *)d error:(NSError *__autoreleasing *)e;
+ (id)unarchiveObjectWithData:(NSData *)d;
@end

@interface NSFileHandle : NSObject
+ (id)fileHandleForWritingAtPath:(NSString *)p;
+ (id)fileHandleForReadingAtPath:(NSString *)p;
- (unsigned long long)seekToEndOfFile;
- (void)seekToFileOffset:(unsigned long long)o;
- (void)writeData:(NSData *)d;
- (NSData *)readDataToEndOfFile;
- (NSData *)readDataOfLength:(NSUInteger)n;
- (NSData *)availableData;
- (void)closeFile;
@end

@interface NSPipe : NSObject
+ (id)pipe;
- (NSFileHandle *)fileHandleForReading;
- (NSFileHandle *)fileHandleForWriting;
@end

@interface NSTask : NSObject
+ (NSTask *)launchedTaskWithLaunchPath:(NSString *)p arguments:(NSArray *)a;
- (void)setLaunchPath:(NSString *)p;
- (void)setArguments:(NSArray *)a;
- (void)setEnvironment:(NSDictionary *)e;
- (void)setCurrentDirectoryPath:(NSString *)p;
- (void)setStandardOutput:(id)o;
- (void)setStandardInput:(id)o;
- (void)launch;
- (BOOL)launchAndReturnError:(NSError *__autoreleasing *)e;
- (void)waitUntilExit;
- (BOOL)isRunning;
- (int)terminationStatus;
- (NSInteger)terminationReason;
- (void)terminate;
- (void)setTerminationHandler:(void (^)(NSTask *))b;
@end

@interface NSObject (Five)
- (BOOL)isEqualTo:(id)o;
@end

@interface NSPredicate : NSObject
+ (id)predicateWithBlock:(BOOL (^)(id, NSDictionary *))b;
@end

@interface NSArray (Five)
- (NSArray *)filteredArrayUsingPredicate:(NSPredicate *)p;
@end

@interface NSBackgroundActivityScheduler : NSObject
- (id)initWithIdentifier:(NSString *)i;
- (void)setInterval:(double)d;
- (void)setRepeats:(BOOL)b;
- (void)scheduleWithBlock:(void (^)(void (^)(NSInteger)))b;
- (void)invalidate;
@end

@interface NSAppleEventManager : NSObject
+ (id)sharedAppleEventManager;
- (id)currentAppleEvent;
@end

extern CFTypeRef TISCopyCurrentKeyboardLayoutInputSource(void);
extern CFTypeRef TISGetInputSourceProperty(CFTypeRef, CFTypeRef);

extern CFTypeRef kTISPropertyUnicodeKeyLayoutData;
extern CFTypeRef kTISPropertyInputSourceLanguages;
extern CFTypeRef kTISNotifySelectedKeyboardInputSourceChanged;

extern CFTypeRef CFDataCreateCopy(CFTypeRef, CFTypeRef);
extern CFTypeRef UTTypeCreatePreferredIdentifierForTag(CFTypeRef, CFTypeRef, CFTypeRef);

extern CFTypeRef kUTTagClassFilenameExtension;
extern CFTypeRef kUTTypeImage;
extern CFTypeRef kUTTypeMovie;

extern const unsigned char *CFDataGetBytePtr(CFTypeRef);
extern unsigned char UTTypeConformsTo(CFTypeRef, CFTypeRef);
extern unsigned char LMGetKbdType(void);
extern int UCKeyTranslate(const void *, unsigned short, unsigned short, unsigned, unsigned,
                          unsigned, unsigned *, unsigned long, unsigned long *, unsigned short *);

static int alive;

@class Node;

static __unsafe_unretained Node *live[64];

@interface Node : NSObject {
@public
    NSString *name;
    Node *next;
    int n;
    BOOL b;
    float f;
}
@end

@implementation Node

- (id)init {
    self = [super init];
    alive++;
    for (int i = 0; i < 64; i++)
        if (!live[i]) {
            live[i] = self;
            break;
        }
    return self;
}

- (void)dealloc {
    alive--;
    for (int i = 0; i < 64; i++)
        if (live[i] == self)
            live[i] = nil;
}

+ (BOOL)supportsSecureCoding {
    return YES;
}

- (void)encodeWithCoder:(NSCoder *)c {
    [c encodeObject:name forKey:@"$name"];
    [c encodeObject:next forKey:@"next"];
    [c encodeInt:n forKey:@"n"];
    [c encodeBool:b forKey:@"b"];
    [c encodeFloat:f forKey:@"f"];
}

- (id)initWithCoder:(NSCoder *)c {
    self = [self init];
    name = [c decodeObjectOfClass:[NSString class] forKey:@"$name"];
    next = [c decodeObjectOfClass:[Node class] forKey:@"next"];
    n = [c decodeIntForKey:@"n"];
    b = [c decodeBoolForKey:@"b"];
    f = [c decodeFloatForKey:@"f"];
    return self;
}

@end

@interface Plain : NSObject
@end

@implementation Plain

- (void)encodeWithCoder:(NSCoder *)c {
}

- (id)initWithCoder:(NSCoder *)c {
    return [super init];
}

@end

static void archives(void) {
    NSError *e = nil;
    NSDictionary *d = @{
        @"s" : @"é😀",
        @"n" : @(1L << 40),
        @"r" : @1.5,
        @"t" : [NSDate dateWithTimeIntervalSince1970:7],
        @"a" : @[ @1, @"x", [NSNull null] ],
        @"u" : [NSURL URLWithString:@"https://a.b/c"],
        @"d" : [@"abc" dataUsingEncoding:4]
    };

    NSData *x = [NSKeyedArchiver archivedDataWithRootObject:d requiringSecureCoding:NO error:&e];
    OK(x && [[NSKeyedUnarchiver unarchiveObjectWithData:x] isEqual:d]);
    @autoreleasepool {
        Node *a = [Node new], *b = [Node new];
        a->name = @"a";
        a->next = b;
        a->n = -3;
        a->b = YES;
        a->f = 2.5;
        b->name = @"a";
        b->next = a;
        NSData *y = [NSKeyedArchiver archivedDataWithRootObject:a
                                          requiringSecureCoding:YES
                                                          error:&e];
        Node *c = [NSKeyedUnarchiver unarchivedObjectOfClass:[Node class] fromData:y error:&e];
        OK(c && c->next->next == c && c->n == -3 && c->b && c->f == 2.5f);
        STR(c->next->name, @"a");
        c->next->next = nil;
        b->next = nil;
        e = nil;
        int before = alive;
        OK([NSKeyedUnarchiver unarchivedObjectOfClass:[NSString class] fromData:y
                                                error:&e] == nil &&
           [e code] == 4864);

        y = [NSKeyedArchiver archivedDataWithRootObject:a requiringSecureCoding:YES error:nil];
        for (NSUInteger i = 0; i < 20 * [y length]; i++)
            @autoreleasepool {
                NSMutableData *m = [y mutableCopy];
                ((unsigned char *)[m mutableBytes])[i % [y length]] = arc4random();
                Node *z = [NSKeyedUnarchiver unarchivedObjectOfClass:[Node class]
                                                            fromData:m
                                                               error:nil];
                z = nil;
            }
        @autoreleasepool {
            for (int i = 0; i < 64; i++)
                if (live[i] && live[i] != a && live[i] != b) {
                    Node *o = live[i];
                    o->next = nil;
                }
        }

        OK(alive == before);
    }

    if (alive)
        printf("%d nodes left\n", alive);
    OK(alive == 0);
    e = nil;
    OK([NSKeyedArchiver archivedDataWithRootObject:[Plain new]
                             requiringSecureCoding:YES
                                             error:&e] == nil &&
       [e code] == 4866);
    OK([NSKeyedUnarchiver unarchivedObjectOfClass:[NSArray class]
                                         fromData:[@"junk" dataUsingEncoding:4]
                                            error:&e] == nil);
}

static void handles(void) {
    NSString *p =
        [NSTemporaryDirectory() stringByAppendingPathComponent:[[NSUUID UUID] UUIDString]];
    OK([NSFileHandle fileHandleForWritingAtPath:p] == nil);
    [@"one" writeToFile:p atomically:NO encoding:4 error:nil];
    NSFileHandle *h = [NSFileHandle fileHandleForWritingAtPath:p];
    OK([h seekToEndOfFile] == 3);
    [h writeData:[@"two" dataUsingEncoding:4]];
    [h closeFile];
    BOOL threw = NO;
    @try {
        [h writeData:[@"x" dataUsingEncoding:4]];
    } @catch (id x) {
        threw = YES;
    }
    OK(threw);
    h = [NSFileHandle fileHandleForReadingAtPath:p];
    OK([[h readDataOfLength:4] length] == 4 &&
       [[h readDataToEndOfFile] isEqual:[@"wo" dataUsingEncoding:4]]);
    [[NSFileManager defaultManager] removeItemAtPath:p error:nil];
}

static void tasks(void) {
    NSTask *t = [NSTask new];
    NSPipe *o = [NSPipe pipe], *i = [NSPipe pipe];
    __block int ended = 0;
    [t setLaunchPath:@"/bin/sh"];
    [t setArguments:@[ @"-c", @"read x; echo \"$x $V\"; pwd; exit 7" ]];
    [t setEnvironment:@{@"V" : @"env"}];
    [t setCurrentDirectoryPath:@"/usr"];
    [t setStandardOutput:o];
    [t setStandardInput:i];
    [t setTerminationHandler:^(NSTask *q) { ended = [q terminationStatus]; }];
    [t launch];
    [[i fileHandleForWriting] writeData:[@"in\n" dataUsingEncoding:4]];
    NSString *s = [[NSString alloc] initWithData:[[o fileHandleForReading] readDataToEndOfFile]
                                        encoding:4];
    STR(s, @"in env\n/usr\n");
    [t waitUntilExit];
    OK(![t isRunning] && [t terminationStatus] == 7 && [t terminationReason] == 1);
    for (int k = 0; k < 200 && !ended; k++)
        usleep(5000);
    OK(ended == 7);
    t = [NSTask launchedTaskWithLaunchPath:@"/bin/sleep" arguments:@[ @"20" ]];
    OK([t isRunning]);
    [t terminate];
    [t waitUntilExit];
    OK([t terminationReason] == 2 && [t terminationStatus] == 15);
    NSError *e = nil;
    t = [NSTask new];
    [t setLaunchPath:@"/no/such"];
    OK(![t launchAndReturnError:&e] && [e code] == 4);
    BOOL threw = NO;
    @try {
        [t launch];
    } @catch (id x) {
        threw = YES;
    }
    OK(threw);
}

static void rest(void) {
    STR(([[@[ @"a", @"bb", @"c" ]
            filteredArrayUsingPredicate:[NSPredicate
                                            predicateWithBlock:^BOOL(id o, NSDictionary *d) {
                                                return [o length] == 1;
                                            }]] componentsJoinedByString:@""]),
        @"ac");
    __block int runs = 0;
    NSBackgroundActivityScheduler *b =
        [[NSBackgroundActivityScheduler alloc] initWithIdentifier:@"x"];
    [b setInterval:0.02];
    [b setRepeats:YES];
    [b scheduleWithBlock:^(void (^done)(NSInteger)) {
        runs++;
        done(1);
    }];
    usleep(300000);
    [b invalidate];
    usleep(30000);
    int r = runs;
    OK(r >= 3);
    usleep(60000);
    OK(runs == r);
    OK([[NSAppleEventManager sharedAppleEventManager] currentAppleEvent] == nil);
    OK([(id) @"a" isEqualTo:@"a"] && ![(id) @"a" isEqualTo:nil]);
    R q = NSInsetRect((R){1, 2, 10, 20}, 1, 2);
    OK(q.x == 2 && q.y == 4 && q.w == 8 && q.h == 16 && NSPointInRect((P){2, 4}, q) &&
       !NSPointInRect((P){10, 4}, q) && NSZeroRect.w == 0);
    CFTypeRef k = TISCopyCurrentKeyboardLayoutInputSource(),
              l = TISGetInputSourceProperty(k, kTISPropertyUnicodeKeyLayoutData),
              c = CFDataCreateCopy(0, l);
    OK(CFDataCreateCopy(0, 0) == 0);
    OK([(__bridge NSArray *)TISGetInputSourceProperty(k, kTISPropertyInputSourceLanguages) count] >
           0 &&
       kTISNotifySelectedKeyboardInputSourceChanged);
    CFRelease(k);
    unsigned dead = 0;
    unsigned long n = 0;
    unsigned short u[4] = {0};
    OK(UCKeyTranslate(CFDataGetBytePtr(c), 49, 3, 0, LMGetKbdType(), 1, &dead, 4, &n, u) == 0 &&
       n == 1 && u[0] == ' ');
    int letters = 0;
    for (int x = 0; x < 128; x++) {
        UCKeyTranslate(CFDataGetBytePtr(c), x, 3, 0, 40, 1, &dead, 4, &n, u);
        unsigned short low = n ? u[0] : 0;
        UCKeyTranslate(CFDataGetBytePtr(c), x, 3, 2, 40, 1, &dead, 4, &n, u);
        letters += low >= 'a' && low <= 'z' && n && u[0] == low - 32;
    }

    if (letters != 26)
        printf("%d letters\n", letters);
    OK(letters == 26);
    OK(UCKeyTranslate("not a layout", 0, 3, 0, 40, 1, &dead, 4, &n, u) != 0);
    CFRelease(c);
    CFTypeRef t = UTTypeCreatePreferredIdentifierForTag(kUTTagClassFilenameExtension,
                                                        (__bridge CFTypeRef) @"PNG", 0);
    OK(UTTypeConformsTo(t, kUTTypeImage) && !UTTypeConformsTo(t, kUTTypeMovie));
    CFRelease(t);
    t = UTTypeCreatePreferredIdentifierForTag(kUTTagClassFilenameExtension,
                                              (__bridge CFTypeRef) @"mp4", 0);
    OK(UTTypeConformsTo(t, kUTTypeMovie));
    CFRelease(t);
    t = UTTypeCreatePreferredIdentifierForTag(kUTTagClassFilenameExtension,
                                              (__bridge CFTypeRef) @"zzz", 0);
    OK(t && !UTTypeConformsTo(t, kUTTypeImage));
    CFRelease(t);
}

typedef void (*Call)(CFTypeRef, void *, unsigned long, void *, const unsigned *,
                     const unsigned long long *);

extern CFTypeRef FSEventStreamCreate(CFTypeRef, Call, void *, CFTypeRef, unsigned long long, double,
                                     unsigned);
extern void FSEventStreamSetDispatchQueue(CFTypeRef, void *);
extern void FSEventStreamScheduleWithRunLoop(CFTypeRef, CFTypeRef, CFTypeRef);
extern void FSEventStreamStop(CFTypeRef);
extern void FSEventStreamInvalidate(CFTypeRef);
extern void FSEventStreamRelease(CFTypeRef);
extern void FSEventStreamFlushSync(CFTypeRef);
extern unsigned char FSEventStreamStart(CFTypeRef);
extern void *dispatch_queue_create(const char *, void *);
extern char *strstr(const char *, const char *);

extern const CFTypeRef kCFRunLoopDefaultMode;

extern int CFRunLoopRunInMode(CFTypeRef, double, unsigned char);

static char seen[8192];
static int calls;
static unsigned long long lastid;

static void on(CFTypeRef s, void *info, unsigned long n, void *paths, const unsigned *f,
               const unsigned long long *ids) {
    calls++;
    if (info != &calls)
        bad++;
    for (unsigned long i = 0; i < n; i++) {
        char *p = ((char **)paths)[i];
        if (ids[i] <= lastid)
            bad++;
        lastid = ids[i];
        char *t = strstr(p, "/fsw");
        snprintf(seen + strlen(seen), sizeof seen - strlen(seen), "%s:%x ", t ? t + 4 : p, f[i]);
    }
}

static int saw(const char *t) {
    for (int i = 0; i < 300 && !strstr(seen, t); i++)
        usleep(5000);
    int r = strstr(seen, t) != 0;
    if (!r)
        printf("not seen: %s in: %s\n", t, seen);
    return r;
}

static void changes(void) {
    NSFileManager *m = [NSFileManager defaultManager];
    NSString *r = [NSTemporaryDirectory()
        stringByAppendingPathComponent:[NSString stringWithFormat:@"fsw%d", getpid()]];
    [m createDirectoryAtPath:[r stringByAppendingString:@"/in"]
        withIntermediateDirectories:YES
                         attributes:nil
                              error:nil];
    long ctx[5] = {0, (long)&calls, 0, 0, 0};
    NSData *d = [@"x" dataUsingEncoding:4];
    char want[200];
    int pid = getpid();
    CFTypeRef s =
        FSEventStreamCreate(0, on, ctx, (__bridge CFTypeRef) @[ r ], ~0ULL, 0.02, 0x10 | 2);
    OK(!FSEventStreamStart(s));
    FSEventStreamSetDispatchQueue(s, dispatch_queue_create("w", 0));
    OK(FSEventStreamStart(s));
    [m createFileAtPath:[r stringByAppendingString:@"/in/a"] contents:d attributes:nil];
    snprintf(want, 200, "%d/in/a:11", pid);
    OK(saw(want));
    [m createDirectoryAtPath:[r stringByAppendingString:@"/new/deep"]
        withIntermediateDirectories:YES
                         attributes:nil
                              error:nil];
    snprintf(want, 200, "%d/new/deep:201", pid);
    OK(saw(want));
    [m createFileAtPath:[r stringByAppendingString:@"/new/deep/b"] contents:d attributes:nil];
    snprintf(want, 200, "%d/new/deep/b:11", pid);
    OK(saw(want));
    seen[0] = 0;
    [m removeItemAtPath:[r stringByAppendingString:@"/in/a"] error:nil];
    snprintf(want, 200, "%d/in/a:102", pid);
    OK(saw(want));
    FSEventStreamStop(s);
    int c = calls;
    [m createFileAtPath:[r stringByAppendingString:@"/in/c"] contents:d attributes:nil];
    usleep(80000);
    OK(calls == c);
    FSEventStreamInvalidate(s);
    FSEventStreamRelease(s);

    NSString *later = [r stringByAppendingString:@"/later/x"];
    seen[0] = 0;
    s = FSEventStreamCreate(0, on, ctx,
                            (__bridge CFTypeRef) @[ later, [r stringByAppendingString:@"/in"] ],
                            ~0ULL, 0, 2);
    FSEventStreamScheduleWithRunLoop(s, CFRunLoopGetCurrent(), kCFRunLoopDefaultMode);
    OK(FSEventStreamStart(s));
    [m createFileAtPath:[r stringByAppendingString:@"/in/d"] contents:d attributes:nil];
    FSEventStreamFlushSync(s);
    snprintf(want, 200, "%d/in/:0", pid);
    OK(strstr(seen, want) != 0);
    [m createDirectoryAtPath:later withIntermediateDirectories:YES attributes:nil error:nil];
    for (int i = 0; i < 10; i++)
        CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.02, 0);
    [m createFileAtPath:[later stringByAppendingString:@"/e"] contents:d attributes:nil];
    for (int i = 0; i < 10; i++)
        CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.02, 0);
    snprintf(want, 200, "%d/later/x/:0", pid);
    OK(saw(want));
    FSEventStreamStop(s);
    FSEventStreamInvalidate(s);
    FSEventStreamRelease(s);
    [m removeItemAtPath:r error:nil];
}

static void on_uncaught(NSException *e) {
    printf("handler %s: %s\n", [[e name] UTF8String], [[e reason] UTF8String]);
    fflush(0);
}

int main(int c, char **v) {
    if (c > 1 && !strcmp(v[1], "uncaught")) {
        NSSetUncaughtExceptionHandler(on_uncaught);
        OK(NSGetUncaughtExceptionHandler() == on_uncaught);
        [NSException raise:@"Boom" format:@"on purpose"];
    }

    void (*all[])(void) = {archives, handles, tasks, rest, changes};
    for (int i = 0; i < 5; i++)
        @autoreleasepool {
            all[i]();
        }
    printf(bad ? "foundation5: %d problems\n" : "foundation5 ok\n", bad);
    return bad ? 1 : 0;
}
