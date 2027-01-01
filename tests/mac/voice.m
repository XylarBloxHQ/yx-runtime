#include "appkit.h"

typedef unsigned int u32;
typedef int i32;
typedef unsigned long long u64;
typedef short i16;

typedef struct {
    double rate;
    u32 id, flags, packet, per_packet, frame, channels, bits, pad;
} Format;

typedef struct {
    u32 selector, scope, element;
} Address;

typedef struct {
    u32 channels, size;
    void *data;
} Buffer;

typedef struct {
    u32 count;
    Buffer buffers[4];
} List;

typedef struct {
    double low, high;
} Range;

typedef i32 (*Io)(u32, const void *, const List *, const void *, List *, const void *, void *);
typedef i32 (*Feed)(void *, u32 *, List *, void **, void *);

i32 AudioObjectGetPropertyData(u32, const Address *, u32, const void *, u32 *, void *);
i32 AudioObjectSetPropertyData(u32, const Address *, u32, const void *, u32, const void *);
i32 AudioObjectAddPropertyListener(u32, const Address *, void *, void *);
i32 AudioDeviceCreateIOProcID(u32, Io, void *, void **);
i32 AudioDeviceDestroyIOProcID(u32, void *);
i32 AudioDeviceStart(u32, void *);
i32 AudioDeviceStop(u32, void *);
i32 AudioConverterNew(const Format *, const Format *, void **);
i32 AudioConverterFillComplexBuffer(void *, Feed, void *, u32 *, List *, void *);
i32 AudioConverterDispose(void *);
double sin(double);
int atoi(const char *);

@interface NSButton : NSView
- (void)performClick:(id)sender;
- (NSString *)title;
@end

@interface NSNotificationCenter : NSObject
+ (id)defaultCenter;
- (id)addObserverForName:(NSString *)name
                  object:(id)object
                   queue:(id)queue
              usingBlock:(void (^)(id))block;
@end

@interface AVCaptureDevice : NSObject
+ (NSInteger)authorizationStatusForMediaType:(NSString *)type;
+ (void)requestAccessForMediaType:(NSString *)type completionHandler:(void (^)(BOOL))then;
+ (AVCaptureDevice *)defaultDeviceWithMediaType:(NSString *)type;
+ (NSArray *)devicesWithMediaType:(NSString *)type;
- (NSString *)uniqueID;
- (NSString *)localizedName;
- (BOOL)hasMediaType:(NSString *)type;
@end

extern NSString *const AVMediaTypeAudio;
extern NSString *const AVMediaTypeVideo;

enum { ALL = 'glob', IN = 'inpt', OUT = 'outp', SYSTEM = 1, ROOM = 1 << 17 };

static int bad, step;
static u32 microphone, speakers;
static Format heard, wanted = {48000, 'lpcm', 12, 2, 1, 2, 1, 16, 0};
static void *converter, *recording, *playing;
static float ring[ROOM];
static volatile long put, taken;
static volatile int blocks, answers, allowed, sheets;
static long played;
static i16 voice[ROOM];
static long length;
static float room[4096];

#define OK(c)                                            \
    do {                                                 \
        if (!(c)) {                                      \
            bad++;                                       \
            printf("FAIL line %d: %s\n", __LINE__, #c);  \
        }                                                \
    } while (0)

static i32 get(u32 object, u32 selector, u32 scope, void *to, u32 size) {
    return AudioObjectGetPropertyData(object, &(Address){selector, scope, 0}, 0, 0, &size, to);
}

static i32 set(u32 object, u32 selector, u32 scope, const void *from, u32 size) {
    return AudioObjectSetPropertyData(object, &(Address){selector, scope, 0}, 0, 0, size, from);
}

static i32 record(u32 device, const void *now, const List *in, const void *at, List *out,
                  const void *later, void *context) {
    const float *from = in->buffers[0].data;
    long count = in->buffers[0].size / heard.frame;
    blocks++;
    for (long i = 0; i < count; i++)
        ring[(put + i) % ROOM] = from[i * heard.channels];
    put += count;
    return 0;
}

static i32 play(u32 device, const void *now, const List *in, const void *at, List *out,
                const void *later, void *context) {
    float *to = out->buffers[0].data;
    long count = out->buffers[0].size / 8;
    for (long i = 0; i < count; i++, played++)
        to[2 * i] = to[2 * i + 1] = .5 * sin(played * 2 * 3.14159265358979 * 1000 / 48000);
    return 0;
}

static i32 feed(void *of, u32 *count, List *to, void **packets, void *context) {
    long n = put - taken;
    if (n > *count)
        n = *count;
    if (n > 4096 / heard.channels)
        n = 4096 / heard.channels;
    for (long i = 0; i < n; i++)
        for (u32 c = 0; c < heard.channels; c++)
            room[i * heard.channels + c] = ring[(taken + i) % ROOM];
    taken += n;
    *count = n;
    to->buffers[0] = (Buffer){heard.channels, n * heard.frame, room};
    return n ? 0 : 1;
}

static void convert(void) {
    while (put - taken >= 480 && length + 480 <= ROOM) {
        u32 count = 480;
        List to = {1, {{1, 960, voice + length}}};
        AudioConverterFillComplexBuffer(converter, feed, 0, &count, &to, 0);
        length += count;
    }
}

static int loudest(long from) {
    int most = 0;
    for (long i = from; i < length; i++) {
        int value = voice[i] < 0 ? -voice[i] : voice[i];
        if (value > most)
            most = value;
    }
    return most;
}

static double pitch(long from) {
    long crossings = 0;
    for (long i = from + 1; i < length; i++)
        crossings += voice[i - 1] < 0 && voice[i] >= 0;
    return crossings * 48000. / (length - from);
}

static id find(NSView *in, const char *title) {
    for (NSView *view in [in subviews]) {
        if ([view isKindOfClass:[NSButton class]] &&
            !strcmp([[(NSButton *)view title] UTF8String], title))
            return view;
        id below = find(view, title);
        if (below)
            return below;
    }
    return nil;
}

static id button(const char *title) {
    for (NSWindow *window in [NSApp windows]) {
        id found = find([window contentView], title);
        if (found)
            return found;
    }
    return nil;
}

static void later(double seconds, void (^then)(void)) {
    dispatch_after(dispatch_time(0, seconds * 1e9), &_dispatch_main_q, then);
}

static void open_devices(void) {
    u32 frames, alive = 0;
    i32 owner = 0;
    Range range;
    char name[256] = "";

    OK(!get(SYSTEM, 'dIn ', ALL, &microphone, 4) && microphone);
    OK(!get(SYSTEM, 'dOut', ALL, &speakers, 4) && speakers);
    OK(!get(microphone, 'name', IN, name, sizeof name));
    OK(!get(microphone, 'livn', IN, &alive, 4) && alive);
    OK(!get(microphone, 'oink', IN, &owner, 4) && owner == -1);
    OK(!get(microphone, 'sfmt', IN, &heard, sizeof heard));
    OK(heard.rate == 48000 && heard.channels && heard.bits == 32);
    OK(!get(microphone, 'bsz#', IN, &range, sizeof range));
    frames = 480 * heard.frame;
    OK(range.low <= frames && range.high >= frames);
    OK(!set(microphone, 'bsiz', IN, &frames, 4));
    OK(!get(microphone, 'ltnc', IN, &frames, 4));
    OK(!get(microphone, 'stm#', IN, &frames, 4));
    OK(!AudioConverterNew(&heard, &wanted, &converter));
    printf("microphone \"%s\", %u channels\n", name, heard.channels);

    OK(!AudioDeviceCreateIOProcID(speakers, play, 0, &playing));
    OK(!AudioDeviceStart(speakers, playing));
    OK(!AudioDeviceCreateIOProcID(microphone, record, 0, &recording));
    OK(!AudioDeviceStart(microphone, recording));
}

static void look_for_devices(void) {
    AVCaptureDevice *device = [AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeAudio];
    OK(device != nil && [device hasMediaType:AVMediaTypeAudio]);
    OK(!strcmp([[device uniqueID] UTF8String], "quiet-mic"));
    OK(!strcmp([[device localizedName] UTF8String], "Silent microphone"));
    OK([[AVCaptureDevice devicesWithMediaType:AVMediaTypeAudio] count] == 1);
    OK([[AVCaptureDevice devicesWithMediaType:AVMediaTypeVideo] count] == 0);
    OK([AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeVideo] == nil);
    OK([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeVideo] == 1);
}

static void next(void) {
    static long before;
    convert();
    switch (step++) {
    case 0:
        look_for_devices();
        OK([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio] ==
           atoi(getenv("STATUS")));
        [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio
                                 completionHandler:^(BOOL yes) {
                                     answers++;
                                     allowed = yes;
                                 }];
        open_devices();
        later(0.8, ^{ next(); });
        break;
    case 1:
        printf("before the answer: %d blocks, loudest %d\n", blocks, loudest(0));
        OK(!sheets && !button("Allow") && !button("Don't allow"));
        OK([[[NSApplication sharedApplication] windows] count] == 1);
        later(0.5, ^{ next(); });
        break;
    case 2:
        before = length;
        OK(answers == 1 && !button("Allow"));
        later(1, ^{ next(); });
        break;
    case 3:
        printf("after it: allowed %d, status %ld, loudest %d, pitch %.0f, %ld frames a second\n",
               allowed, [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio],
               loudest(before), pitch(before), length - before);
        OK(allowed == ([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio] == 3));
        OK(length - before > 43000 && length - before < 56000);
        if (allowed)
            OK(loudest(before) > 15000 && loudest(before) < 17500 && fabs(pitch(before) - 1000) < 5);
        else
            OK(loudest(before) == 0);
        OK(!AudioDeviceStop(microphone, recording));
        OK(!AudioDeviceDestroyIOProcID(microphone, recording));
        OK(!AudioDeviceStop(speakers, playing));
        OK(!AudioDeviceDestroyIOProcID(speakers, playing));
        AudioConverterDispose(converter);
        printf(bad ? "voice: %d problems\n" : "voice: all right\n", bad);
        fflush(0);
        exit(bad != 0);
    }
}

int main(void) {
    NSApplication *app = [NSApplication sharedApplication];
    [app setActivationPolicy:0];
    [[NSNotificationCenter defaultCenter] addObserverForName:@"NSWindowWillBeginSheetNotification"
                                                      object:nil
                                                       queue:nil
                                                  usingBlock:^(id note) {
                                                      sheets++;
                                                  }];
    NSWindow *window = [[NSWindow alloc] initWithContentRect:R(0, 0, 900, 600)
                                                   styleMask:15
                                                     backing:2
                                                       defer:NO];
    [window makeKeyAndOrderFront:nil];
    later(0.5, ^{ next(); });
    [app run];
    return 0;
}
