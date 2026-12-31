#include "foundation.h"

typedef struct __attribute__((packed, aligned(4))) {
    long long v;
    int scale;
    unsigned flags;
    long long epoch;
} CMTime;

typedef struct {
    CMTime length, shown, decoded;
} Timing;

typedef const void *R;

typedef struct {
    int w, h;
} Dim;

CMTime CMTimeMake(long long, int);
CMTime CMTimeMakeWithSeconds(double, int);
CMTime CMSampleBufferGetPresentationTimeStamp(R);
double CMTimeGetSeconds(CMTime);
int CMTimeCompare(CMTime, CMTime);

extern const CMTime kCMTimeInvalid;

int CMBlockBufferCreateWithMemoryBlock(R, void *, unsigned long, R, R, unsigned long, unsigned long,
                                       unsigned, R *);
int CMBlockBufferGetDataPointer(R, unsigned long, unsigned long *, unsigned long *, char **);
int CMBlockBufferReplaceDataBytes(const void *, R, unsigned long, unsigned long);
unsigned long CMBlockBufferGetDataLength(R);
int CMVideoFormatDescriptionCreateFromH264ParameterSets(R, unsigned long,
                                                        const unsigned char *const *,
                                                        const unsigned long *, int, R *);
int CMVideoFormatDescriptionGetH264ParameterSetAtIndex(R, unsigned long, const unsigned char **,
                                                       unsigned long *, unsigned long *, int *);
Dim CMVideoFormatDescriptionGetDimensions(R);
unsigned CMFormatDescriptionGetMediaSubType(R);
int CMSampleBufferCreate(R, R, unsigned char, R, R, R, long, long, const Timing *, long,
                         const unsigned long *, R *);
R CMSampleBufferGetDataBuffer(R);
R CMSampleBufferGetFormatDescription(R);
long CMSampleBufferGetNumSamples(R);
int CVPixelBufferCreate(R, unsigned long, unsigned long, unsigned, R, R *);
int CVPixelBufferLockBaseAddress(R, unsigned long);
int CVPixelBufferUnlockBaseAddress(R, unsigned long);
void *CVPixelBufferGetBaseAddress(R);
void *CVPixelBufferGetBaseAddressOfPlane(R, unsigned long);
unsigned long CVPixelBufferGetWidth(R);
unsigned long CVPixelBufferGetHeight(R);
unsigned long CVPixelBufferGetBytesPerRow(R);
unsigned long CVPixelBufferGetPlaneCount(R);
unsigned long CVPixelBufferGetBytesPerRowOfPlane(R, unsigned long);
unsigned CVPixelBufferGetPixelFormatType(R);

extern R kCVPixelBufferPixelFormatTypeKey;
extern R kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder;
extern R kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder;
extern R kCFBooleanFalse;

void CFRelease(R);
long CFGetRetainCount(R);

typedef struct {
    void *f, *ctx;
} Call;

int VTDecompressionSessionCreate(R, R, R, R, const Call *, R *);
int VTDecompressionSessionDecodeFrame(R, R, unsigned, void *, unsigned *);
int VTDecompressionSessionFinishDelayedFrames(R);
int VTDecompressionSessionWaitForAsynchronousFrames(R);
int VTSessionCopyProperty(R, R, R, void *);
void VTDecompressionSessionInvalidate(R);
unsigned char VTIsHardwareDecodeSupported(unsigned);
unsigned char VTDecompressionSessionCanAcceptFormatDescription(R, R);
int VTCopyVideoEncoderList(R, R *);
int VTCompressionSessionCreate(R, int, int, unsigned, R, R, R, void *, void *, R *);

enum { W = 322, H = 240, N = 30 };

static NSData *want;
static int got, wrong, worst, lost, order = 1;
static CMTime last;
static unsigned kind;

static void frame(void *ctx, void *src, int status, unsigned flags, R b, CMTime t, CMTime d) {
    if (status || !b) {
        lost++;
        return;
    }
    if (got && CMTimeCompare(last, t) >= 0)
        order = 0;
    last = t;
    OK(t.v == (long)src && t.scale == 30 && d.v == 1);
    OK(CVPixelBufferGetWidth(b) == W && CVPixelBufferGetHeight(b) == H &&
       CVPixelBufferGetPixelFormatType(b) == kind);
    CVPixelBufferLockBaseAddress(b, 1);
    int i = t.v;
    if (kind == 'BGRA') {
        const unsigned char *w = [want bytes] + i * W * H * 4;
        for (int y = 0; y < H; y++) {
            unsigned char *g = CVPixelBufferGetBaseAddress(b) + y * CVPixelBufferGetBytesPerRow(b);
            for (int x = 0; x < W * 4; x++) {
                int e = g[x] - w[y * W * 4 + x];
                if (e < 0)
                    e = -e;
                if (e > worst)
                    worst = e;
            }
        }
    } else {
        const unsigned char *w = [want bytes] + i * W * H * 3 / 2;
        for (int p = 0; p < 3; p++) {
            int pw = p ? W / 2 : W, ph = p ? H / 2 : H;
            int nv = kind != 'y420' && p;
            for (int y = 0; y < ph; y++) {
                unsigned char *g = CVPixelBufferGetBaseAddressOfPlane(b, nv ? 1 : p) +
                                   y * CVPixelBufferGetBytesPerRowOfPlane(b, nv ? 1 : p);
                for (int x = 0; x < pw; x++)
                    if ((nv ? g[x * 2 + p - 1] : g[x]) != w[y * pw + x])
                        wrong++;
            }

            w += pw * ph;
        }
    }

    CVPixelBufferUnlockBaseAddress(b, 1);
    got++;
}

typedef struct {
    const unsigned char *p;
    unsigned long n;
    int shown;
} Nal;

static Nal nal[400];
static int nals;

static R sample(Nal *u, R fmt, int broken) {
    R b, s;
    unsigned long n = u->n + 4;
    OK(!CMBlockBufferCreateWithMemoryBlock(0, 0, n, 0, 0, 0, n, 1, &b));
    unsigned char h[4] = {u->n >> 24, u->n >> 16, u->n >> 8, u->n};
    CMBlockBufferReplaceDataBytes(h, b, 0, 4);
    CMBlockBufferReplaceDataBytes(u->p, b, 4, u->n);
    char *p;
    unsigned long all;
    OK(!CMBlockBufferGetDataPointer(b, 0, 0, &all, &p) && all == n);
    if (broken)
        for (int i = 0; i < n; i++)
            p[i] = 0xff;
    Timing t = {CMTimeMake(1, 30), CMTimeMake(u->shown, 30), kCMTimeInvalid};
    OK(!CMSampleBufferCreate(0, b, 1, 0, 0, fmt, 1, 1, &t, 1, &n, &s));
    OK(CMSampleBufferGetDataBuffer(s) == b && CMSampleBufferGetFormatDescription(s) == fmt &&
       CMSampleBufferGetNumSamples(s) == 1 &&
       CMSampleBufferGetPresentationTimeStamp(s).v == u->shown);
    CFRelease(b);
    return s;
}

int main(int c, char **v) {
    @autoreleasepool {
        CMTime a = CMTimeMake(3, 2);
        OK(sizeof a == 24 && CMTimeGetSeconds(a) == 1.5 && a.flags == 1);
        OK(CMTimeCompare(a, CMTimeMake(1500, 1000)) == 0 && CMTimeCompare(a, CMTimeMake(2, 1)) < 0);
        OK(CMTimeMakeWithSeconds(1.5, 1000000).v == 1500000);
        OK(CMTimeGetSeconds(kCMTimeInvalid) != CMTimeGetSeconds(kCMTimeInvalid));
        R pb;
        OK(!CVPixelBufferCreate(0, 17, 9, '420v', 0, &pb) && CVPixelBufferGetPlaneCount(pb) == 2 &&
           CVPixelBufferGetBytesPerRowOfPlane(pb, 1) >= 18);
        CFRelease(pb);
        OK(CVPixelBufferCreate(0, 0, 9, '420v', 0, &pb) != 0);
        NSData *f = [NSData dataWithContentsOfFile:[NSString stringWithUTF8String:v[1]]];
        const unsigned char *b = [f bytes];
        unsigned long n = [f length];
        long start = -1;
        R set[2];
        const unsigned char *ps[2];
        unsigned long zs[2];
        int have = 0;
        for (unsigned long i = 0; i <= n; i++) {
            int mark = i == n || (i + 3 < n && !b[i] && !b[i + 1] && b[i + 2] == 1);
            if (!mark)
                continue;
            if (start >= 0) {
                unsigned long e = i;
                while (e > start && !b[e - 1])
                    e--;
                int k = b[start] & 31;
                if (k == 7 || k == 8) {
                    ps[k - 7] = b + start;
                    zs[k - 7] = e - start;
                    have |= k - 6;
                } else if (k == 1 || k == 5) {
                    nal[nals].p = b + start;
                    nal[nals++].n = e - start;
                }
            }

            start = i + 3;
        }

        OK(have == 3 && nals == N);
        NSData *ord = [NSData dataWithContentsOfFile:[NSString stringWithUTF8String:v[4]]];
        const char *q = [ord bytes];
        for (int i = 0; i < nals; i++) {
            nal[i].shown = 0;
            while (*q >= '0' && *q <= '9')
                nal[i].shown = nal[i].shown * 10 + *q++ - '0';
            q++;
        }

        R fmt;
        OK(!CMVideoFormatDescriptionCreateFromH264ParameterSets(0, 2, ps, zs, 4, &fmt));
        Dim d = CMVideoFormatDescriptionGetDimensions(fmt);
        OK(d.w == W && d.h == H && CMFormatDescriptionGetMediaSubType(fmt) == 'avc1');
        const unsigned char *p;
        unsigned long z, cnt;
        int pre;
        OK(!CMVideoFormatDescriptionGetH264ParameterSetAtIndex(fmt, 1, &p, &z, &cnt, &pre) &&
           z == zs[1] && cnt == 2 && pre == 4 && p[0] == ps[1][0]);
        unsigned kinds[] = {'y420', '420v', 'BGRA'};
        Call call = {frame, 0};
        for (int k = 0; k < 3; k++) {
            kind = kinds[k];
            got = wrong = lost = 0;
            want =
                [NSData dataWithContentsOfFile:[NSString stringWithUTF8String:v[k == 2 ? 3 : 2]]];
            NSDictionary *o =
                [NSDictionary dictionaryWithObject:[NSNumber numberWithInt:kind]
                                            forKey:(__bridge id)kCVPixelBufferPixelFormatTypeKey];
            R s = 0;
            OK(!VTDecompressionSessionCreate(0, fmt, 0, (__bridge R)o, &call, &s) && s);
            R hw = 0;
            OK(!VTSessionCopyProperty(
                   s, kVTDecompressionPropertyKey_UsingHardwareAcceleratedVideoDecoder, 0, &hw) &&
               hw == kCFBooleanFalse);
            OK(VTDecompressionSessionCanAcceptFormatDescription(s, fmt));
            for (int i = 0; i < nals; i++) {
                R m = sample(nal + i, fmt, 0);
                unsigned info;
                OK(!VTDecompressionSessionDecodeFrame(s, m, 9, (void *)(long)nal[i].shown, &info));
                CFRelease(m);
            }

            OK(!VTDecompressionSessionFinishDelayedFrames(s));
            OK(!VTDecompressionSessionWaitForAsynchronousFrames(s));
            OK(got == N && !wrong && !lost && order);
            int was = got;
            for (int i = 0; i < 3; i++) {
                R m = sample(nal + i, fmt, 0);
                VTDecompressionSessionDecodeFrame(s, m, 9, (void *)(long)nal[i].shown, 0);
                CFRelease(m);
            }

            last = CMTimeMake(-1, 30);
            VTDecompressionSessionFinishDelayedFrames(s);
            OK(got + lost == was + 3 && !lost);
            R m = sample(nal, fmt, 1);
            OK(VTDecompressionSessionDecodeFrame(s, m, 9, 0, 0) == -12909 && lost == 1);
            CFRelease(m);
            VTDecompressionSessionInvalidate(s);
            CFRelease(s);
            order = 1;
        }

        printf("30 frames in 3 formats, BGRA differs from ffmpeg by at most %d\n", worst);
        OK(worst <= 40);
        R s = 0;
        NSDictionary *must = [NSDictionary
            dictionaryWithObject:[NSNumber numberWithBool:YES]
                          forKey:
                              (__bridge id)
                                  kVTVideoDecoderSpecification_RequireHardwareAcceleratedVideoDecoder];
        OK(VTDecompressionSessionCreate(0, fmt, (__bridge R)must, 0, &call, &s) == -12906 && !s);
        OK(!VTIsHardwareDecodeSupported('vp09'));
        R l = 0;
        OK(!VTCopyVideoEncoderList(0, &l) && [(__bridge NSArray *)l count] == 0);
        OK(VTCompressionSessionCreate(0, 64, 64, 'avc1', 0, 0, 0, 0, 0, &s) == -12908);
        printf(bad ? "media1: %d wrong\n" : "media1: all right\n", bad);
        return bad != 0;
    }
}
