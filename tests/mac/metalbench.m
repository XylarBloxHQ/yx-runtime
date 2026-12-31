#include "metal.h"

#define N 10000

int open(const char *, int, ...);
long read(int, void *, unsigned long);

static id p1, p2, smp;
static id<Tex> pics[64], target;
static id<Buf> quad, ib, cb;
static const Vtx QUAD[] = {{-1, 1, {0, 255, 0, 255}},
                           {-1, -1, {0, 255, 0, 255}},
                           {1, 1, {0, 255, 0, 255}},
                           {1, -1, {0, 255, 0, 255}}};

static double cpu(int clock) {
    struct timespec_ t;
    clock_gettime(clock, &t);
    return t.s + t.ns * 1e-9;
}

static void draws(id<Render> e, int from, int to, int bytes) {
    [e setRenderPipelineState:p1];
    [e setVertexBuffer:quad offset:0 atIndex:16];
    [e setVertexBuffer:cb offset:0 atIndex:1];
    [e setFragmentBuffer:cb offset:0 atIndex:0];
    [e setFragmentBuffer:cb offset:0 atIndex:1];
    [e setFragmentSamplerState:smp atIndex:0];
    [e setFragmentTexture:pics[0] atIndex:0];
    [e setFragmentTexture:pics[1] atIndex:1];
    float k[4] = {1, 1, 1, 1};
    for (int i = from; i < to; i++) {
        if (i % 50 == 0)
            [e setRenderPipelineState:i / 50 & 1 ? p2 : p1];
        if (i % 4 == 0) {
            [e setFragmentTexture:pics[i / 4 % 63] atIndex:0];
            [e setFragmentTexture:pics[i / 4 % 63 + 1] atIndex:1];
        }
        if (bytes) {
            Uni u = {{0, 0, 0, 0}, .5, .01};
            [e setVertexBytes:&u length:sizeof u atIndex:1];
            [e setFragmentBytes:k length:16 atIndex:0];
        } else {
            [e setVertexBufferOffset:i * 256 atIndex:1];
            [e setFragmentBufferOffset:i * 256 + 32 atIndex:0];
            [e setFragmentBufferOffset:i * 256 + 48 atIndex:1];
        }

        [e drawIndexedPrimitives:3 indexCount:6 indexType:0 indexBuffer:ib indexBufferOffset:0];
    }
}

static id<Render> subs[4];

static void *part(void *q) {
    long k = (long)q;
    draws(subs[k], N / 4 * k, N / 4 * (k + 1), 0);
    [subs[k] endEncoding];
    return 0;
}

int main(void) {
    @autoreleasepool {
        double t0 = CACurrentMediaTime();
        start();
        printf("device ready after %.0f ms\n", (CACurrentMediaTime() - t0) * 1e3);
        quad = [dev newBufferWithBytes:QUAD length:sizeof QUAD options:0];
        unsigned short ix[] = {0, 1, 2, 2, 1, 3};
        ib = [dev newBufferWithBytes:ix length:12 options:0];
        cb = [dev newBufferWithLength:N * 256 options:0];
        for (int i = 0; i < N; i++) {
            Uni u = {{(i % 100) / 50.f - 1, (i / 100) / 50.f - 1, 0, 0}, .5, .01};
            memcpy((char *)[cb contents] + i * 256, &u, sizeof u);
            float k[8] = {1, 1, 1, 1, .1, .1, .1, 1};
            memcpy((char *)[cb contents] + i * 256 + 32, k, 32);
        }

        uint32_t px[16 * 16];
        for (int i = 0; i < 64; i++) {
            memset(px, i * 4, sizeof px);
            pics[i] = texture(70, 16, 16, 1, 1, NO);
            [pics[i] replaceRegion:(MRegion) { {0, 0, 0}, {16, 16, 1} }
                       mipmapLevel:0
                             slice:0
                         withBytes:px
                       bytesPerRow:64
                     bytesPerImage:1024];
        }

        smp = [dev newSamplerStateWithDescriptor:[MTLSamplerDescriptor new]];
        double t = CACurrentMediaTime();
        p1 = pipe_(pdesc(@"fmany", 80));
        double t2 = CACurrentMediaTime();
        MTLRenderPipelineDescriptor *d = pdesc(@"fmany", 80);
        d.colorAttachments[0].blendingEnabled = YES;
        d.colorAttachments[0].destinationRGBBlendFactor = 5;
        p2 = pipe_(d);
        printf("pipelines: %.1f and %.1f ms\n", (t2 - t) * 1e3, (CACurrentMediaTime() - t2) * 1e3);
        target = texture(80, 1280, 720, 5, 2, NO);
        const char *names[] = {"offsets", "bytes", "4 threads"};
        for (int mode = 0; mode < 3; mode++) {
            double enc = 0, all = cpu(2), wall = CACurrentMediaTime();
            int frames = 300;
            id<Cmd> last[3] = {nil, nil, nil};
            for (int f = 0; f < frames; f++)
                @autoreleasepool {
                    [last[f % 3] waitUntilCompleted];
                    id<Cmd> c = [queue commandBuffer];
                    double s = CACurrentMediaTime();
                    MTLRenderPassDescriptor *r = pass(target, 0, 0, 0, 1);
                    if (mode == 2) {
                        id<Many> m = [c parallelRenderCommandEncoderWithDescriptor:r];
                        pthread_t h[4];
                        for (int i = 0; i < 4; i++)
                            subs[i] = [m renderCommandEncoder];
                        for (long i = 1; i < 4; i++)
                            pthread_create(&h[i], 0, part, (void *)i);
                        part(0);
                        for (int i = 1; i < 4; i++)
                            pthread_join(h[i], 0);
                        for (int i = 0; i < 4; i++)
                            subs[i] = nil;
                        [m endEncoding];
                    } else {
                        id<Render> e = [c renderCommandEncoderWithDescriptor:r];
                        draws(e, 0, N, mode);
                        [e endEncoding];
                    }

                    [c commit];
                    enc += CACurrentMediaTime() - s;
                    last[f % 3] = c;
                }
            for (int i = 0; i < 3; i++)
                [last[i] waitUntilCompleted];
            wall = CACurrentMediaTime() - wall;
            all = cpu(2) - all;
            printf("%-9s %5.0f ns a draw while encoding, %5.0f ns of all CPU time, %4.0f frames a "
                   "second with %d draws each\n",
                   names[mode], enc / frames / N * 1e9, all / frames / N * 1e9, frames / wall, N);
            fflush(0);
        }

        char line[200];
        int f = open("/proc/self/status", 0);
        static char all[8192];
        long n = read(f, all, 8191);
        for (long i = 0; i + 6 < n; i++)
            if (!memcmp(all + i, "VmRSS:", 6)) {
                int k = 0;
                while (all[i] != '\n' && k < 199)
                    line[k++] = all[i++];
                line[k] = 0;
                printf("%s\n", line);
            }
    }

    return bad;
}
