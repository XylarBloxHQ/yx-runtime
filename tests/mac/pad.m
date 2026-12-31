typedef unsigned int u32;
typedef int i32;
typedef unsigned long long u64;
typedef unsigned char u8;
typedef const void *CF;
typedef signed char OK;

int printf(const char *, ...);
int snprintf(char *, unsigned long, const char *, ...);
char *getenv(const char *);
int strcmp(const char *, const char *);
int open(const char *, int, ...);
long write(int, const void *, unsigned long);
int usleep(u32);
int rename(const char *, const char *);
int unlink(const char *);
int memcmp(const void *, const void *, unsigned long);

__attribute__((objc_root_class))
@interface NSObject {
    Class isa;
}
+ (id)alloc;
- (id)init;
- (OK)isKindOfClass:(Class)c;
+ (Class)class;
@end

@interface NSString : NSObject
- (const char *)UTF8String;
@end

@interface NSArray : NSObject
- (unsigned long)count;
- (id)objectAtIndex:(unsigned long)i;
+ (id)arrayWithObjects:(const id *)o count:(unsigned long)n;
@end

@interface NSSet : NSObject
- (NSArray *)allObjects;
- (unsigned long)count;
@end

@interface NSDictionary : NSObject
- (id)objectForKey:(id)k;
- (unsigned long)count;
+ (id)dictionaryWithObjects:(const id *)o forKeys:(const id *)k count:(unsigned long)n;
@end

@interface NSNumber : NSObject
+ (id)numberWithInt:(int)v;
- (int)intValue;
@end

@interface NSNotificationCenter : NSObject
+ (id)defaultCenter;
- (void)addObserver:(id)o selector:(SEL)s name:(NSString *)n object:(id)x;
@end

@interface GCControllerButtonInput : NSObject
- (float)value;
- (OK)isPressed;
- (void)setValueChangedHandler:(void (^)(GCControllerButtonInput *, float, OK))b;
- (void)setPressedChangedHandler:(void (^)(GCControllerButtonInput *, float, OK))b;
@end

@interface GCControllerAxisInput : NSObject
- (float)value;
@end

@interface GCControllerDirectionPad : NSObject
- (GCControllerAxisInput *)xAxis;
- (GCControllerAxisInput *)yAxis;
- (GCControllerButtonInput *)up;
- (GCControllerButtonInput *)left;
- (void)setValueChangedHandler:(void (^)(GCControllerDirectionPad *, float, float))b;
@end

@interface GCExtendedGamepad : NSObject
- (GCControllerButtonInput *)buttonA;
- (GCControllerButtonInput *)buttonX;
- (GCControllerButtonInput *)buttonY;
- (GCControllerButtonInput *)leftTrigger;
- (GCControllerDirectionPad *)dpad;
- (GCControllerDirectionPad *)leftThumbstick;
- (GCControllerDirectionPad *)rightThumbstick;
- (NSDictionary *)elements;
- (NSDictionary *)buttons;
- (NSDictionary *)dpads;
- (GCControllerButtonInput *)touchpadButton;
@end

@interface GCXboxGamepad : GCExtendedGamepad
@end

@interface GCDualSenseGamepad : GCExtendedGamepad
@end

@interface Battery : NSObject
- (float)batteryLevel;
- (long)batteryState;
@end

@interface Haptics : NSObject
- (Haptics *)createEngineWithLocality:(NSString *)l;
- (OK)startAndReturnError:(id *)e;
- (Haptics *)createPlayerWithPattern:(id)p error:(id *)e;
- (OK)startAtTime:(double)t error:(id *)e;
@end

@interface GCController : NSObject
+ (NSArray *)controllers;
- (GCExtendedGamepad *)extendedGamepad;
- (NSString *)vendorName;
- (NSString *)productCategory;
- (Battery *)battery;
- (Haptics *)haptics;
- (long)playerIndex;
- (void)setPlayerIndex:(long)i;
+ (OK)supportsHIDDevice:(CF)d;
@end

@interface CHHapticEventParameter : NSObject
- (id)initWithParameterID:(NSString *)i value:(float)v;
@end

@interface CHHapticEvent : NSObject
- (id)initWithEventType:(NSString *)t
             parameters:(NSArray *)p
           relativeTime:(double)r
               duration:(double)d;
@end

@interface CHHapticPattern : NSObject
- (id)initWithEvents:(NSArray *)e parameters:(NSArray *)p error:(id *)x;
@end

extern NSString *const GCInputButtonA;
extern NSString *const GCControllerDidConnectNotification;
extern NSString *const GCControllerDidDisconnectNotification;
extern NSString *const GCHapticsLocalityLeftHandle;
extern NSString *const GCHapticsLocalityLeftTrigger;
extern NSString *const CHHapticEventTypeHapticContinuous;
extern NSString *const CHHapticEventParameterIDHapticIntensity;
extern float GCHapticDurationInfinite;
extern CF const kCFRunLoopDefaultMode;

CF CFRunLoopGetCurrent(void);
i32 CFRunLoopRunInMode(CF, double, u8);
u64 CFGetTypeID(CF);
u64 IOHIDElementGetTypeID(void);
CF IOHIDManagerCreate(CF, u32);
i32 IOHIDManagerOpen(CF, u32);
void IOHIDManagerSetDeviceMatchingMultiple(CF, CF);
CF IOHIDManagerCopyDevices(CF);

typedef void (*DevCall)(void *, i32, void *, CF);

void IOHIDManagerRegisterDeviceMatchingCallback(CF, DevCall, void *);
void IOHIDManagerRegisterDeviceRemovalCallback(CF, DevCall, void *);
void IOHIDManagerScheduleWithRunLoop(CF, CF, CF);
CF IOHIDDeviceCreate(CF, u32);
u32 IOHIDDeviceGetService(CF);
CF IOHIDDeviceGetProperty(CF, CF);
i32 IOHIDDeviceOpen(CF, u32);
void IOHIDDeviceScheduleWithRunLoop(CF, CF, CF);

typedef void (*Gone)(void *, i32, void *);

void IOHIDDeviceRegisterRemovalCallback(CF, Gone, void *);

typedef void (*Report)(void *, i32, void *, u32, u32, u8 *, long);

void IOHIDDeviceRegisterInputReportCallback(CF, u8 *, long, Report, void *);
i32 IOHIDDeviceSetReport(CF, u32, long, const u8 *, long);
CF IOHIDDeviceCopyMatchingElements(CF, CF, u32);
i32 IOHIDDeviceGetValue(CF, CF, CF *);
u32 IOHIDElementGetUsagePage(CF);
u32 IOHIDElementGetUsage(CF);
u32 IOHIDElementGetType(CF);
long IOHIDElementGetLogicalMax(CF);
long IOHIDValueGetIntegerValue(CF);
CF IOServiceMatching(const char *);
CF IORegistryEntryIDMatching(u64);
u32 IOServiceGetMatchingService(u32, CF);
i32 IOObjectRelease(u32);
CF IORegistryEntryCreateCFProperty(u32, CF, CF, u32);
i32 IORegistryEntryGetParentEntry(u32, const char *, u32 *);
i32 IORegistryEntryGetRegistryEntryID(u32, u64 *);
void *IONotificationPortCreate(u32);
void IONotificationPortDestroy(void *);
u32 IONotificationPortGetMachPort(void *);
i32 IOServiceAddMatchingNotification(void *, const char *, CF, void (*)(void *, u32), void *,
                                     u32 *);
void IODispatchCalloutFromMessage(void *, void *, void *);
u32 IOIteratorNext(u32);
i32 mach_msg(void *, i32, u32, u32, u32, u32, u32);

extern const u32 kIOMasterPortDefault;

i32 FFIsForceFeedback(u32);
CF IOPSCopyPowerSourcesInfo(void);
CF IOPSCopyPowerSourcesList(CF);

static int bad, came, went, matched, removed, gone;
static char root[600];

#define CHECK(c, ...)                      \
    do {                                   \
        if (!(c)) {                        \
            bad++;                         \
            printf("line %d: ", __LINE__); \
            printf(__VA_ARGS__);           \
            printf("\n");                  \
        }                                  \
    } while (0)

static const char *path(const char *n) {
    static char b[4][900];
    static int i;
    i = (i + 1) & 3;
    snprintf(b[i], 900, "%s/%s", root, n);
    return b[i];
}

typedef struct {
    long s, us;
    unsigned short t, c;
    int v;
} Ev;

static void send(int fd, int t, int c, int v) {
    Ev e[2] = {{0, 0, t, c, v}, {0}};
    if (write(fd, e, 48) != 48) {
        bad++;
        printf("cannot write\n");
    }
    usleep(20000);
}

static void turn(void) {
    for (int i = 0; i < 5; i++)
        CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.02, 0);
}

@interface Watcher : NSObject
@end

@implementation Watcher

- (void)came:(id)n {
    came++;
}

- (void)went:(id)n {
    went++;
}

@end

static void on_match(void *c, i32 r, void *s, CF d) {
    matched++;
}

static void on_remove(void *c, i32 r, void *s, CF d) {
    removed++;
}

static void on_gone(void *c, i32 r, void *s) {
    gone++;
}

static int news;

static void on_news(void *c, u32 it) {
    for (u32 o; (o = IOIteratorNext(it)); IOObjectRelease(o))
        news += *(int *)c;
}

static void look(void *port) {
    static char m[0x1018];
    if (!port)
        return;
    while (!mach_msg(m, 0x102, 0, sizeof m, IONotificationPortGetMachPort(port), 0, 0))
        IODispatchCalloutFromMessage(0, m, port);
}

static u8 rep[64];
static long rep_len;
static u32 rep_id;

static void on_report(void *c, i32 r, void *s, u32 t, u32 id, u8 *b, long n) {
    rep_len = n;
    rep_id = id;
}

static CF find(CF d, u32 page, u32 usage) {
    NSArray *l = (id)IOHIDDeviceCopyMatchingElements(d, 0, 0);
    for (unsigned long i = 0; i < [l count]; i++) {
        CF e = [l objectAtIndex:i];
        if (IOHIDElementGetUsagePage(e) == page && IOHIDElementGetUsage(e) == usage)
            return e;
    }

    return 0;
}

static long val(CF d, u32 page, u32 usage) {
    CF e = find(d, page, usage), v = 0;
    if (!e || IOHIDDeviceGetValue(d, e, &v) || !v)
        return -999;
    return IOHIDValueGetIntegerValue(v);
}

static id want(int usage) {
    id k[2] = {@"DeviceUsagePage", @"DeviceUsage"},
       o[2] = {[NSNumber numberWithInt:1], [NSNumber numberWithInt:usage]};
    return [NSDictionary dictionaryWithObjects:o forKeys:k count:2];
}

static int prop(CF d, NSString *k) {
    return [(NSNumber *)IOHIDDeviceGetProperty(d, k) intValue];
}

int main(void) {
    const char *r = getenv("YX_INPUT");
    if (!r) {
        printf("run tests/mac/pad.sh first and set YX_INPUT\n");
        return 1;
    }
    snprintf(root, sizeof root, "%s", r);
    Watcher *w = [[Watcher alloc] init];
    [[NSNotificationCenter defaultCenter] addObserver:w
                                             selector:@selector(came:)
                                                 name:GCControllerDidConnectNotification
                                               object:0];
    [[NSNotificationCenter defaultCenter] addObserver:w
                                             selector:@selector(went:)
                                                 name:GCControllerDidDisconnectNotification
                                               object:0];

    u32 pc = IOServiceGetMatchingService(kIOMasterPortDefault,
                                         IOServiceMatching("IOPlatformExpertDevice"));
    CHECK(pc, "computer");
    CHECK(!IORegistryEntryCreateCFProperty(pc, @"IOPlatformUUID", 0, 0) &&
              !IORegistryEntryCreateCFProperty(pc, @"IOPlatformSerialNumber", 0, 0) &&
              !IORegistryEntryCreateCFProperty(pc, @"model", 0, 0),
          "identity");
    CHECK(!IOObjectRelease(pc) && IOObjectRelease(pc), "release");
    CHECK(!IOServiceGetMatchingService(0, IOServiceMatching("AppleNothing")), "unknown class");
    CHECK([(NSArray *)IOPSCopyPowerSourcesList(IOPSCopyPowerSourcesInfo()) count] < 9, "batteries");
    NSArray *l = [GCController controllers];
    printf("%lu controllers\n", [l count]);
    CF mode = @"TestPads", m = IOHIDManagerCreate(0, 0);
    id wants[3] = {want(4), want(5), want(8)};
    IOHIDManagerSetDeviceMatchingMultiple(m, [NSArray arrayWithObjects:wants count:3]);
    CHECK(!IOHIDManagerOpen(m, 0), "open");
    IOHIDManagerRegisterDeviceMatchingCallback(m, on_match, 0);
    IOHIDManagerRegisterDeviceRemovalCallback(m, on_remove, 0);
    IOHIDManagerScheduleWithRunLoop(m, CFRunLoopGetCurrent(), mode);
    while (CFRunLoopRunInMode(mode, 0, 1) == 4)
        ;
    NSSet *set = (id)IOHIDManagerCopyDevices(m);
    printf("%lu HID devices, %d matched\n", set ? [set count] : 0, matched);
    if (![l count]) {
        CHECK(!set && !matched, "devices without devices");
        printf(bad ? "pad: wrong\n" : "pad: nothing plugged in, ok\n");
        return bad != 0;
    }

    CHECK([l count] == 2 && matched == 2 && [set count] == 2, "count");
    GCController *xb = 0, *ds = 0;
    for (unsigned long i = 0; i < [l count]; i++) {
        GCController *c = [l objectAtIndex:i];
        printf("%s (%s)\n", [[c vendorName] UTF8String], [[c productCategory] UTF8String]);
        if ([[c extendedGamepad] isKindOfClass:[GCXboxGamepad class]])
            xb = c;
        if ([[c extendedGamepad] isKindOfClass:[GCDualSenseGamepad class]])
            ds = c;
    }

    CHECK(xb && ds, "kinds");
    if (!xb || !ds)
        return 1;
    int fx = open(path("dev/event5"), 2), fd = open(path("dev/event6"), 2),
        ft = open(path("dev/event7"), 2), fj = open(path("dev/event8"), 2),
        fr = open(path("dev/hidraw3"), 2);

    GCExtendedGamepad *g = [xb extendedGamepad];
    send(fx, 1, 0x130, 1);
    CHECK([[g buttonA] isPressed] && [[g buttonA] value] == 1 && ![[g buttonX] isPressed], "A");
    send(fx, 1, 0x133, 1);
    CHECK([[g buttonX] isPressed] && ![[g buttonY] isPressed], "X");
    send(fx, 3, 0, 32767);
    send(fx, 3, 1, -32768);
    CHECK([[[g leftThumbstick] xAxis] value] == 1 && [[[g leftThumbstick] yAxis] value] == 1 &&
              [[[g leftThumbstick] up] value] == 1,
          "stick %f %f", [[[g leftThumbstick] xAxis] value], [[[g leftThumbstick] yAxis] value]);
    send(fx, 3, 3, 10);
    CHECK([[[g rightThumbstick] xAxis] value] == 0, "noise");
    send(fx, 3, 2, 128);
    float t = [[g leftTrigger] value];
    CHECK(t > .5 && t < .51, "trigger %f", t);
    send(fx, 3, 16, -1);
    CHECK([[[g dpad] left] isPressed] && [[[g dpad] xAxis] value] == -1, "dpad");
    CHECK([[g elements] count] == 16 && [[[g buttons] objectForKey:GCInputButtonA] isPressed] &&
              [[g dpads] count] == 3,
          "elements %lu", [[g elements] count]);
    GCExtendedGamepad *p = [ds extendedGamepad];
    send(fd, 1, 0x134, 1);
    CHECK([[p buttonX] isPressed] && ![[p buttonY] isPressed], "square");
    send(ft, 1, 0x110, 1);
    CHECK([[p touchpadButton] isPressed], "touchpad");
    [xb setPlayerIndex:1];
    CHECK([xb playerIndex] == 1 && [ds playerIndex] == -1, "player");
    CHECK([ds battery] && [[ds battery] batteryLevel] == .75f && [[ds battery] batteryState] == 1 &&
              ![xb battery],
          "battery");

    __block int calls = 0, presses = 0;
    __block float last = -1, dx = 0;
    [[g buttonA] setValueChangedHandler:^(GCControllerButtonInput *b, float v, OK on) {
        calls++;
        last = v;
    }];
    [[g buttonA]
        setPressedChangedHandler:^(GCControllerButtonInput *b, float v, OK on) { presses++; }];
    [[g leftThumbstick]
        setValueChangedHandler:^(GCControllerDirectionPad *d, float x, float y) { dx = x; }];
    turn();
    send(fx, 1, 0x130, 0);
    turn();
    CHECK(last == 0 && calls >= 1 && presses >= 1, "handler: %d calls, %d presses, last %f", calls,
          presses, last);
    int before = calls;
    send(fx, 3, 0, -32768);
    turn();
    CHECK(dx == -1 && calls == before, "stick handler %f, %d", dx, calls - before);

    CF joy = 0, sony = 0;
    for (unsigned long i = 0; i < [set count]; i++) {
        CF d = [[set allObjects] objectAtIndex:i];
        int v = prop(d, @"VendorID");
        if (v == 0x79)
            joy = d;
        if (v == 0x54c)
            sony = d;
    }

    CHECK(joy && sony, "devices");
    if (!joy || !sony)
        return 1;
    CHECK(prop(joy, @"PrimaryUsage") == 4 &&
              !strcmp([(NSString *)IOHIDDeviceGetProperty(joy, @"Product") UTF8String],
                      "Generic USB Joystick") &&
              !IOHIDDeviceGetProperty(joy, @"SerialNumber"),
          "properties");
    CHECK([GCController supportsHIDDevice:sony] && ![GCController supportsHIDDevice:joy],
          "who is supported");
    CHECK(prop(sony, @"MaxInputReportSize") == 8 && prop(sony, @"MaxOutputReportSize") == 48,
          "report sizes %d %d", prop(sony, @"MaxInputReportSize"),
          prop(sony, @"MaxOutputReportSize"));
    CF hat = find(joy, 1, 0x39), b3 = find(joy, 9, 3);
    CHECK(hat && b3 && IOHIDElementGetLogicalMax(hat) == 7 && IOHIDElementGetType(b3) == 2 &&
              CFGetTypeID(b3) == IOHIDElementGetTypeID() && CFGetTypeID(b3) != CFGetTypeID(mode),
          "elements");
    CHECK(val(joy, 1, 0x39) == 8 && val(joy, 1, 0x30) == 127, "at rest: %ld %ld", val(joy, 1, 0x39),
          val(joy, 1, 0x30));
    send(fj, 3, 16, 1);
    send(fj, 3, 17, 1);
    send(fj, 1, 0x122, 1);
    send(fj, 3, 5, 200);
    CHECK(val(joy, 1, 0x39) == 3 && val(joy, 9, 3) == 1 && val(joy, 9, 4) == 0 &&
              val(joy, 1, 0x35) == 200,
          "joystick %ld %ld %ld", val(joy, 1, 0x39), val(joy, 9, 3), val(joy, 1, 0x35));

    u64 nr = 0;
    u32 s = IOHIDDeviceGetService(sony), up = 0, up2 = 0, up3 = 0;
    CHECK(!IORegistryEntryGetRegistryEntryID(s, &nr) && nr, "registry number");
    u32 s2 = IOServiceGetMatchingService(0, IORegistryEntryIDMatching(nr));
    CHECK(s2, "service by number");
    CHECK(!FFIsForceFeedback(s2) && FFIsForceFeedback(IOHIDDeviceGetService(joy)),
          "force feedback");
    CHECK(!IORegistryEntryGetParentEntry(s, "IOService", &up) &&
              [(NSNumber *)IORegistryEntryCreateCFProperty(up, @"bInterfaceNumber", 0, 0)
                  intValue] == 3 &&
              !IORegistryEntryGetParentEntry(up, "IOService", &up2) &&
              IORegistryEntryCreateCFProperty(up2, @"USB Product Name", 0, 0) &&
              IORegistryEntryGetParentEntry(up2, "IOService", &up3),
          "parents");
    CF raw = IOHIDDeviceCreate(0, s2);
    CHECK(raw && !IOHIDDeviceOpen(raw, 0), "raw open");
    CHECK(IOHIDDeviceOpen(joy, 0) == (i32)0xe00002e2, "open without the right to it");
    IOHIDDeviceRegisterInputReportCallback(raw, rep, sizeof rep, on_report, 0);
    IOHIDDeviceRegisterRemovalCallback(raw, on_gone, 0);
    CF rmode = @"HIDAPI_1";
    IOHIDDeviceScheduleWithRunLoop(raw, CFRunLoopGetCurrent(), rmode);
    u8 in[8] = {1, 10, 20, 30, 40, 5, 0, 0};
    write(fr, in, 8);
    for (int i = 0; i < 20 && !rep_len; i++)
        CFRunLoopRunInMode(rmode, .05, 1);
    CHECK(rep_len == 8 && rep_id == 1 && !memcmp(rep, in, 8), "report %ld bytes, number %u",
          rep_len, rep_id);
    rep_len = 0;
    u8 out[48] = {2, 7, 7};
    CHECK(!IOHIDDeviceSetReport(raw, 1, 2, out, 48), "send report");
    for (int i = 0; i < 20 && !rep_len; i++)
        CFRunLoopRunInMode(rmode, .05, 1);
    CHECK(rep_len == 48 && rep[0] == 2, "a report sent comes back through the pipe: %ld", rep_len);

    Haptics *h = [xb haptics];
    CHECK(h && ![h createEngineWithLocality:GCHapticsLocalityLeftTrigger], "trigger motors");
    Haptics *e = [h createEngineWithLocality:GCHapticsLocalityLeftHandle];
    id err = 0;
    CHECK(e && [e startAndReturnError:&err], "engine");
    id pa =
        [[CHHapticEventParameter alloc] initWithParameterID:CHHapticEventParameterIDHapticIntensity
                                                      value:1];
    id ev = [[CHHapticEvent alloc] initWithEventType:CHHapticEventTypeHapticContinuous
                                          parameters:[NSArray arrayWithObjects:&pa count:1]
                                        relativeTime:0
                                            duration:GCHapticDurationInfinite];
    id pt = [[CHHapticPattern alloc] initWithEvents:[NSArray arrayWithObjects:&ev count:1]
                                         parameters:0
                                              error:&err];
    Haptics *pl = [e createPlayerWithPattern:pt error:&err];
    CHECK(pl && ![pl startAtTime:0 error:&err] && err, "player");

    int plus = 1, minus = 100;
    u32 i1 = 0, i2 = 0;
    void *port = IONotificationPortCreate(0);
    CHECK(port && IONotificationPortGetMachPort(port), "notification port");
    CHECK(
        !IOServiceAddMatchingNotification(port, "IOServiceFirstMatch",
                                          IOServiceMatching("IOHIDDevice"), on_news, &plus, &i1) &&
            !IOServiceAddMatchingNotification(
                port, "IOServiceTerminate", IOServiceMatching("IOHIDDevice"), on_news, &minus, &i2),
        "notifications");
    int had = 0;
    for (u32 o; (o = IOIteratorNext(i1)); IOObjectRelease(o))
        had++;
    CHECK(had == 2 && !IOIteratorNext(i2), "already there: %d", had);
    look(port);
    CHECK(!news, "no news yet");
    CHECK(!came && !went, "too early");
    rename(path("dev/event5"), path("event5"));
    usleep(200000);
    turn();
    CHECK([[GCController controllers] count] == 1 && ![[g buttonX] isPressed], "Xbox pad gone");
    CHECK(went == 1, "told that it is gone: %d", went);
    rename(path("event5"), path("dev/event5"));
    usleep(200000);
    turn();
    CHECK([[GCController controllers] count] == 2, "Xbox pad back");
    CHECK(came == 1, "told that it is back: %d", came);
    unlink(path("dev/event8"));
    usleep(200000);
    while (CFRunLoopRunInMode(mode, 0, 1) == 4)
        ;
    CHECK(removed == 1, "joystick gone: %d", removed);
    unlink(path("dev/event6"));
    usleep(200000);
    CFRunLoopRunInMode(rmode, .05, 1);
    CHECK(gone == 1, "device gone: %d", gone);
    look(port);
    CHECK(news == 200, "news about two devices: %d", news);
    IONotificationPortDestroy(port);
    printf(bad ? "pad: %d wrong\n" : "pad ok\n", bad);
    return bad != 0;
}
