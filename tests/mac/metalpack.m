#include "metal.h"

int open(const char *, int, ...);
long read(int, void *, unsigned long);
long lseek(int, long, int);

@protocol DD
@end

extern id<DD> dispatch_data_create(const void *, unsigned long, void *, void *)
    __attribute__((ns_returns_retained));

@protocol Fn
- (NSUInteger)functionType;
- (NSString *)name;
@end

@protocol Lib2 <Lib>
@end

@protocol Dev2 <Dev>
- (id<Lib2>)newLibraryWithData:(id)d error:(NSError **)e;
@end

int main(void) {
    @autoreleasepool {
        start();
    }
    int f = open(getenv("METAL_PACK"), 0);
    long n = lseek(f, 0, 2);
    lseek(f, 0, 0);
    char *b = malloc(n);
    for (long o = 0; o < n;) {
        long k = read(f, b + o, n - o);
        if (k <= 0)
            return 3;
        o += k;
    }

    int step = getenv("STEP") ? atoi(getenv("STEP")) : 1, libs = 0, made[4] = {0}, failed = 0,
        slow = 0;
    double time[4] = {0}, worst = 0, all = CACurrentMediaTime();
    id<Tex> t0 = nil;
    static id keep[8000];
    int kept = 0;
    MTLVertexDescriptor *v;
    id quadv;
    @autoreleasepool {
        v = [MTLVertexDescriptor new];
        for (int i = 0; i < 16; i++) {
            v.attributes[i].format = 31;
            v.attributes[i].bufferIndex = 16;
        }
        v.layouts[16].stride = 16;
        quadv = [lib newFunctionWithName:@"vmain"];
    }

    for (long o = 0; o + 24 < n; o++)
        if (!memcmp(b + o, "MTLB", 4)) {
            uint64_t size;
            memcpy(&size, b + o + 16, 8);
            if (libs++ % step) {
                o += size - 1;
                continue;
            }
            @autoreleasepool {
                NSError *e = nil;
                id<Lib2> l =
                    [(id<Dev2>)dev newLibraryWithData:dispatch_data_create(b + o, size, 0, 0)
                                                error:&e];
                if (!l) {
                    failed++;
                    continue;
                }
                NSArray *names = [l functionNames];
                for (NSUInteger i = 0; i < [names count]; i++) {
                    id<Fn> fn = [l newFunctionWithName:names[i]];
                    NSUInteger k = [fn functionType];
                    double t = CACurrentMediaTime();
                    id p;
                    e = nil;
                    if (k == 3)
                        p = [dev newComputePipelineStateWithFunction:fn error:&e];
                    else {
                        MTLRenderPipelineDescriptor *d = [MTLRenderPipelineDescriptor new];
                        d.vertexFunction = k == 1 ? fn : quadv;
                        d.fragmentFunction = k == 2 ? fn : nil;
                        d.vertexDescriptor = v;
                        for (int c = 0; c < (k == 2 ? 1 : 0); c++)
                            d.colorAttachments[c].pixelFormat = 80;
                        d.depthAttachmentPixelFormat = 252;
                        p = [dev newRenderPipelineStateWithDescriptor:d error:&e];
                    }

                    t = CACurrentMediaTime() - t;
                    time[k] += t;
                    if (t > worst)
                        worst = t;
                    slow += t > .005;
                    if (p) {
                        made[k]++;
                        if (k != 3)
                            keep[kept++] = p;
                    } else if (failed++ < 8)
                        printf("%s: %s\n", [[fn name] UTF8String],
                               [[e localizedDescription] UTF8String]);
                }
            }

            o += size - 1;
        }
    double got = CACurrentMediaTime() - all;
    id<Cmd> c = [queue commandBuffer];
    t0 = texture(80, 16, 16, 5, 2, NO);
    MTLRenderPassDescriptor *rp = pass(t0, 0, 0, 0, 0);
    rp.depthAttachment.texture = texture(252, 16, 16, 4, 2, NO);
    id<Render> e = [c renderCommandEncoderWithDescriptor:rp];
    for (int i = 0; i < kept; i++)
        [e setRenderPipelineState:keep[i]];
    [e endEncoding];
    [c commit];
    [c waitUntilCompleted];
    printf("got all objects after %.2f s, all compiled after %.2f s\n", got,
           CACurrentMediaTime() - all);
    printf("%d libraries, pipelines: %d vertex %.2f ms each, %d fragment %.2f ms, %d compute %.2f "
           "ms; %d failed, %d over 5 ms, worst %.1f ms, all in %.1f s\n",
           libs, made[1], time[1] * 1e3 / (made[1] + 1e-9), made[2],
           time[2] * 1e3 / (made[2] + 1e-9), made[3], time[3] * 1e3 / (made[3] + 1e-9), failed,
           slow, worst * 1e3, CACurrentMediaTime() - all);
    return failed ? 1 : 0;
}
