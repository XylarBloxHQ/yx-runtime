#include "metal.h"

static const Vtx TRI[] = {
    {0, .8, {255, 0, 0, 255}}, {-.8, -.8, {255, 0, 0, 255}}, {.8, -.8, {255, 0, 0, 255}}};
static const Vtx QUAD[] = {{-1, 1, {0, 255, 0, 255}},
                           {-1, -1, {0, 255, 0, 255}},
                           {1, 1, {0, 255, 0, 255}},
                           {1, -1, {0, 255, 0, 255}}};
static const Uni ONE = {{0, 0, 0, 0}, .5, 1};
static uint8_t px[256 * 256 * 4];
static id<Buf> tri, quad, back;

static void fetch(id<Cmd> c, id<Tex> t, NSUInteger w, NSUInteger h) {
    id<Blit> b = [c blitCommandEncoder];
    [b copyFromTexture:t
                     sourceSlice:0
                     sourceLevel:0
                    sourceOrigin:(MOrigin){0, 0, 0}
                      sourceSize:(MSize){w, h, 1}
                        toBuffer:back
               destinationOffset:0
          destinationBytesPerRow:w * 4
        destinationBytesPerImage:w * h * 4
                         options:0];
    [b endEncoding];
    [c commit];
    [c waitUntilCompleted];
    OK([c status] == 4);
    memcpy(px, [back contents], w * h * 4);
}

static int is(NSUInteger w, NSUInteger x, NSUInteger y, int r, int g, int b) {
    uint8_t *p = px + (y * w + x) * 4;
    int c[] = {r, g, b};
    for (int i = 0; i < 3; i++)
        if (p[i] - c[i] > 2 || c[i] - p[i] > 2) {
            printf("  pixel %lu,%lu is %d %d %d, not %d %d %d\n", x, y, p[0], p[1], p[2], r, g, b);
            return 0;
        }
    return 1;
}

static void triangle(void) {
    id p = pipe_(pdesc(@"fcolor", 70));
    id<Tex> t = texture(70, 64, 64, 5, 2, NO);
    for (int k = 0; k < 4; k++) {
        id<Cmd> c = [queue commandBuffer];
        id<Render> e = [c renderCommandEncoderWithDescriptor:pass(t, 0, 0, 1, 1)];
        [e setRenderPipelineState:p];
        [e setVertexBuffer:tri offset:0 atIndex:16];
        [e setVertexBytes:&ONE length:sizeof ONE atIndex:1];
        if (k) {
            [e setCullMode:2];
            [e setFrontFacingWinding:k == 1];
        }
        if (k == 3) {
            [e setCullMode:0];
            [e setScissorRect:(MCut){0, 0, 64, 32}];
        }
        [e drawPrimitives:3 vertexStart:0 vertexCount:3];
        [e endEncoding];
        fetch(c, t, 64, 64);
        int on = k != 2;
        OK(is(64, 32, 28, on ? 255 : 0, 0, on ? 0 : 255));
        OK(is(64, 3, 60, 0, 0, 255));
        OK(is(64, 10, 10, 0, 0, 255));
        if (k < 2)
            OK(is(64, 12, 56, 255, 0, 0));
        if (k == 3)
            OK(is(64, 32, 40, 0, 0, 255));
    }
}

static void sampling(void) {
    uint8_t four[] = {255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255};
    id<Tex> s = texture(70, 2, 2, 1, 1, NO);
    [s replaceRegion:(MRegion) { {0, 0, 0}, {2, 2, 1} }
          mipmapLevel:0
                slice:0
            withBytes:four
          bytesPerRow:8
        bytesPerImage:16];
    id smp = [dev newSamplerStateWithDescriptor:[MTLSamplerDescriptor new]];
    id<Tex> t = texture(80, 64, 64, 5, 2, NO);
    id<Cmd> c = [queue commandBuffer];
    id<Render> e = [c renderCommandEncoderWithDescriptor:pass(t, 0, 0, 0, 1)];
    [e setRenderPipelineState:pipe_(pdesc(@"ftex", 80))];
    [e setVertexBuffer:quad offset:0 atIndex:16];
    [e setVertexBytes:&ONE length:sizeof ONE atIndex:1];
    [e setFragmentTexture:s atIndex:0];
    [e setFragmentSamplerState:smp atIndex:0];
    [e drawPrimitives:4 vertexStart:0 vertexCount:4];
    [e endEncoding];
    fetch(c, t, 64, 64);
    OK(is(64, 5, 5, 0, 0, 255));
    OK(is(64, 60, 5, 0, 255, 0));
    OK(is(64, 5, 60, 255, 0, 0));
    OK(is(64, 60, 60, 255, 255, 255));
    id<Tex> o = texture(70, 4, 4, 5, 2, NO);
    c = [queue commandBuffer];
    e = [c renderCommandEncoderWithDescriptor:pass(o, 0, 0, 0, 1)];
    [e setRenderPipelineState:pipe_(pdesc(@"ftable", 70))];
    [e setVertexBuffer:quad offset:0 atIndex:16];
    [e setVertexBytes:&ONE length:sizeof ONE atIndex:1];
    uint8_t v[4] = {0, 1, 0, 255};
    for (int i = 0; i < 50; i++) {
        v[0] = i == 49 || i == 3;
        v[1] = i == 40;
        id<Tex> x = texture(70, 1, 1, 1, 1, NO);
        [x replaceRegion:(MRegion) { {0, 0, 0}, {1, 1, 1} }
              mipmapLevel:0
                    slice:0
                withBytes:v
              bytesPerRow:4
            bytesPerImage:4];
        [e setFragmentTexture:x atIndex:i];
    }

    [e drawPrimitives:4 vertexStart:0 vertexCount:4];
    [e endEncoding];
    fetch(c, o, 4, 4);
    OK(is(4, 1, 1, 54, 41, 0));
}

static void depth(void) {
    NSUInteger fs[] = {252, 260, 255, 250};
    for (int k = 0; k < 4; k++) {
        if (fs[k] == 255 && ![dev isDepth24Stencil8PixelFormatSupported])
            continue;
        int st = k == 1 || k == 2;
        id<Tex> t = texture(70, 64, 64, 5, 2, NO), z = texture(fs[k], 64, 64, 4, 2, NO);
        MTLRenderPipelineDescriptor *d = pdesc(@"fcolor", 70);
        d.depthAttachmentPixelFormat = fs[k];
        if (st)
            d.stencilAttachmentPixelFormat = fs[k];
        id p = pipe_(d);
        MTLRenderPassDescriptor *r = pass(t, 0, 0, 1, 1);
        r.depthAttachment.texture = z;
        r.depthAttachment.loadAction = 2;
        r.depthAttachment.clearDepth = 1;
        if (st) {
            r.stencilAttachment.texture = z;
            r.stencilAttachment.loadAction = 2;
        }
        MTLDepthStencilDescriptor *q = [MTLDepthStencilDescriptor new];
        q.depthCompareFunction = 1;
        q.depthWriteEnabled = YES;
        if (st) {
            q.frontFaceStencil.depthStencilPassOperation = 2;
            q.backFaceStencil.depthStencilPassOperation = 2;
        }
        id less = [dev newDepthStencilStateWithDescriptor:q];
        id<Cmd> c = [queue commandBuffer];
        id<Render> e = [c renderCommandEncoderWithDescriptor:r];
        [e setRenderPipelineState:p];
        [e setDepthStencilState:less];
        [e setStencilReferenceValue:7];
        Uni u = ONE;
        u.z = .3;
        [e setVertexBuffer:tri offset:0 atIndex:16];
        [e setVertexBytes:&u length:sizeof u atIndex:1];
        [e drawPrimitives:3 vertexStart:0 vertexCount:3];
        u.z = .6;
        [e setVertexBuffer:quad offset:0 atIndex:16];
        [e setVertexBytes:&u length:sizeof u atIndex:1];
        if (st) {
            q = [MTLDepthStencilDescriptor new];
            q.frontFaceStencil.stencilCompareFunction = 5;
            q.backFaceStencil.stencilCompareFunction = 5;
            [e setDepthStencilState:[dev newDepthStencilStateWithDescriptor:q]];
        }

        [e drawPrimitives:4 vertexStart:0 vertexCount:4];
        [e endEncoding];
        fetch(c, t, 64, 64);
        OK(is(64, 32, 40, 255, 0, 0));
        OK(is(64, 3, 3, 0, 255, 0));
    }
}

static void samples(void) {
    for (NSUInteger n = 2; n <= 8; n *= 2) {
        if (![dev supportsTextureSampleCount:n])
            continue;
        MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:70
                                                                                     width:64
                                                                                    height:64
                                                                                 mipmapped:NO];
        d.textureType = 4;
        d.sampleCount = n;
        d.usage = 4;
        d.storageMode = 2;
        id<Tex> m = [dev newTextureWithDescriptor:d], t = texture(70, 64, 64, 5, 2, NO);
        MTLRenderPipelineDescriptor *q = pdesc(@"fcolor", 70);
        q.sampleCount = n;
        MTLRenderPassDescriptor *r = pass(m, 0, 0, 1, 1);
        r.colorAttachments[0].resolveTexture = t;
        r.colorAttachments[0].storeAction = 2;
        id<Cmd> c = [queue commandBuffer];
        id<Render> e = [c renderCommandEncoderWithDescriptor:r];
        [e setRenderPipelineState:pipe_(q)];
        [e setVertexBuffer:tri offset:0 atIndex:16];
        [e setVertexBytes:&ONE length:sizeof ONE atIndex:1];
        [e drawPrimitives:3 vertexStart:0 vertexCount:3];
        [e endEncoding];
        fetch(c, t, 64, 64);
        OK(is(64, 32, 40, 255, 0, 0));
        int mixed = 0;
        for (int i = 0; i < 4096; i++)
            mixed += px[i * 4] > 10 && px[i * 4] < 245;
        OK(mixed > 40);
    }
}

static void formats(void) {
    static const struct {
        short f;
        char b, w;
    } L[] = {{1, 1, 1},    {10, 1, 1},   {11, 1, 1},   {12, 1, 1},   {13, 1, 1},   {14, 1, 1},
             {20, 2, 1},   {22, 2, 1},   {23, 2, 1},   {24, 2, 1},   {25, 2, 1},   {30, 2, 1},
             {32, 2, 1},   {33, 2, 1},   {34, 2, 1},   {53, 4, 1},   {54, 4, 1},   {55, 4, 1},
             {60, 4, 1},   {62, 4, 1},   {63, 4, 1},   {64, 4, 1},   {65, 4, 1},   {70, 4, 1},
             {71, 4, 1},   {72, 4, 1},   {73, 4, 1},   {74, 4, 1},   {80, 4, 1},   {81, 4, 1},
             {90, 4, 1},   {91, 4, 1},   {92, 4, 1},   {93, 4, 1},   {94, 4, 1},   {103, 8, 1},
             {104, 8, 1},  {105, 8, 1},  {110, 8, 1},  {112, 8, 1},  {113, 8, 1},  {114, 8, 1},
             {115, 8, 1},  {123, 16, 1}, {124, 16, 1}, {125, 16, 1}, {130, 8, 4},  {131, 8, 4},
             {132, 16, 4}, {133, 16, 4}, {134, 16, 4}, {135, 16, 4}, {140, 8, 4},  {141, 8, 4},
             {142, 16, 4}, {143, 16, 4}, {150, 16, 4}, {151, 16, 4}, {152, 16, 4}, {153, 16, 4},
             {250, 2, 1},  {252, 4, 1},  {253, 1, 1}};

    static uint8_t in[4096], out[4096];
    int n = 0;
    for (unsigned k = 0; k < sizeof L / sizeof *L; k++)
        for (int private = 0; private < 2; private ++) {
            NSUInteger b = L[k].b, w = 16, row = 16 / L[k].w * b, size = row * (16 / L[k].w);
            for (unsigned i = 0; i < size; i++)
                in[i] = i * 7 + k;
            if (L[k].f == 252)
                for (int i = 0; i < 256; i++)
                    ((float *)in)[i] = i / 256.f;

            if (L[k].f == 25 || L[k].f == 65 || L[k].f == 115 || L[k].f == 55 || L[k].f == 105 ||
                L[k].f == 125 || L[k].f == 92 || L[k].f == 12 || L[k].f == 22 || L[k].f == 32 ||
                L[k].f == 62 || L[k].f == 72 || L[k].f == 112)
                for (unsigned i = 0; i < size; i++)
                    in[i] = 0x11 + i % 32;
            id<Tex> t = texture(L[k].f, w, w, 1, private ? 2 : 1, NO);
            if (!t) {
                printf("  no format %d\n", L[k].f);
                bad++;
                continue;
            }

            memset(out, 0, 4096);
            MRegion r = {{0, 0, 0}, {w, w, 1}};
            if (private) {
                id<Buf> x = [dev newBufferWithBytes:in length:4096 options:0],
                        y = [dev newBufferWithLength:4096 options:0];
                id<Cmd> c = [queue commandBuffer];
                id<Blit> e = [c blitCommandEncoder];
                [e copyFromBuffer:x
                           sourceOffset:0
                      sourceBytesPerRow:row
                    sourceBytesPerImage:size
                             sourceSize:r.s
                              toTexture:t
                       destinationSlice:0
                       destinationLevel:0
                      destinationOrigin:r.o
                                options:0];
                [e copyFromTexture:t
                                 sourceSlice:0
                                 sourceLevel:0
                                sourceOrigin:r.o
                                  sourceSize:r.s
                                    toBuffer:y
                           destinationOffset:0
                      destinationBytesPerRow:row
                    destinationBytesPerImage:size
                                     options:0];
                [e endEncoding];
                [c commit];
                [c waitUntilCompleted];
                memcpy(out, [y contents], size);
            } else {
                [t replaceRegion:r
                      mipmapLevel:0
                            slice:0
                        withBytes:in
                      bytesPerRow:row
                    bytesPerImage:size];
                [t getBytes:out
                      bytesPerRow:row
                    bytesPerImage:size
                       fromRegion:r
                      mipmapLevel:0
                            slice:0];
            }

            if (memcmp(in, out, size)) {
                printf("  format %d %s: other bytes came back\n", L[k].f,
                       private ? "private" : "managed");
                bad++;
            } else
                n++;
        }
    printf("  %d format round trips\n", n);
}

static void mips(void) {
    static uint8_t in[64 * 64 * 4];
    for (int i = 0; i < 4096; i++) {
        in[i * 4] = i / 64 < 32 ? 200 : 100;
        in[i * 4 + 1] = (i & 1) * 254;
        in[i * 4 + 3] = 255;
    }

    id<Tex> t = texture(70, 64, 64, 1, 1, YES);
    [t replaceRegion:(MRegion) { {0, 0, 0}, {64, 64, 1} }
          mipmapLevel:0
                slice:0
            withBytes:in
          bytesPerRow:256
        bytesPerImage:16384];
    id<Cmd> c = [queue commandBuffer];
    id<Blit> b = [c blitCommandEncoder];
    [b generateMipmapsForTexture:t];
    [b endEncoding];
    [c commit];
    [c waitUntilCompleted];
    uint8_t o[16];
    [t getBytes:o
          bytesPerRow:8
        bytesPerImage:16
           fromRegion:(MRegion) { {0, 0, 0}, {2, 2, 1} }
          mipmapLevel:5
                slice:0];
    OK(o[0] == 200 && o[8] == 100 && o[1] >= 126 && o[1] <= 128);
    [t getBytes:o
          bytesPerRow:4
        bytesPerImage:4
           fromRegion:(MRegion) { {0, 0, 0}, {1, 1, 1} }
          mipmapLevel:6
                slice:0];
    OK(o[0] == 150);
}

static void compute(void) {
    NSError *e = nil;
    id fill = [dev newComputePipelineStateWithFunction:[lib newFunctionWithName:@"cfill"] error:&e],
       tex = [dev newComputePipelineStateWithFunction:[lib newFunctionWithName:@"ctex"] error:&e];
    OK(fill && tex);
    id<Buf> b = [dev newBufferWithLength:4096 options:0],
            p = [dev newBufferWithLength:4096 options:0x20],
            r = [dev newBufferWithLength:4096 options:0];
    id<Tex> t = texture(70, 64, 64, 3, 2, NO);
    id<Cmd> c = [queue commandBuffer];
    id<Blit> x = [c blitCommandEncoder];
    [x fillBuffer:b range:(NSRange){0, 4096} value:0];
    [x copyFromBuffer:b sourceOffset:0 toBuffer:p destinationOffset:0 size:4096];
    [x endEncoding];
    id<Comp> q = [c computeCommandEncoder];
    unsigned add = 5;
    [q setComputePipelineState:fill];
    [q setBuffer:p offset:0 atIndex:0];
    [q setBytes:&add length:4 atIndex:1];
    for (int i = 0; i < 8; i++)
        [q dispatchThreadgroups:(MSize){16, 1, 1} threadsPerThreadgroup:(MSize){64, 1, 1}];
    [q setComputePipelineState:tex];
    [q setTexture:t atIndex:0];
    [q dispatchThreadgroups:(MSize){8, 8, 1} threadsPerThreadgroup:(MSize){8, 8, 1}];
    [q endEncoding];
    x = [c blitCommandEncoder];
    [x copyFromBuffer:p sourceOffset:0 toBuffer:r destinationOffset:0 size:4096];
    [x endEncoding];
    fetch(c, t, 64, 64);
    unsigned *v = [r contents];
    for (unsigned i = 0; i < 1024; i++)
        if (v[i] != 255 * (i + 5)) {
            printf("  %u: %u\n", i, v[i]);
            bad++;
            break;
        }
    OK(is(64, 10, 50, 10, 50, 51));
}

static void draws(void) {
    id p = pipe_(pdesc(@"fcolor", 70));
    id<Tex> t = texture(70, 64, 64, 5, 2, NO);
    unsigned short ix[] = {9, 0, 1, 2, 2, 1, 3};
    id<Buf> ib = [dev newBufferWithBytes:ix length:sizeof ix options:0x10];
    unsigned ind[] = {6, 2, 1, 0, 0, 4, 2, 0, 1};
    id<Buf> in = [dev newBufferWithBytes:ind length:sizeof ind options:0];
    Uni u = {{-.75, .75, .5, 0}, .5, .2};
    for (int k = 0; k < 4; k++) {
        id<Cmd> c = [queue commandBuffer];
        id<Render> e = [c renderCommandEncoderWithDescriptor:pass(t, 0, 0, 1, 1)];
        [e setRenderPipelineState:p];
        [e setVertexBuffer:quad offset:0 atIndex:16];
        [e setVertexBytes:&u length:sizeof u atIndex:1];
        if (k == 0)
            [e drawIndexedPrimitives:3
                          indexCount:6
                           indexType:0
                         indexBuffer:ib
                   indexBufferOffset:2
                       instanceCount:2
                          baseVertex:0
                        baseInstance:0];
        if (k == 1)
            [e drawIndexedPrimitives:3
                           indexType:0
                         indexBuffer:ib
                   indexBufferOffset:0
                      indirectBuffer:in
                indirectBufferOffset:0];
        if (k == 2)
            [e drawPrimitives:4 indirectBuffer:in indirectBufferOffset:20];
        if (k == 3)
            [e drawPrimitives:4 vertexStart:0 vertexCount:4 instanceCount:2 baseInstance:1];
        [e endEncoding];
        fetch(c, t, 64, 64);
        int o = k > 1;
        OK(is(64, 8 + o * 16, 8, 0, 255, 0));
        OK(is(64, 24 + o * 16, 8, 0, 255, 0));
        OK(is(64, 40 + o * 16, 8, 0, 0, 255));
        OK(is(64, 16 + o * 16, 8, 0, 0, 255));
    }

    id<Tex> a = texture(70, 64, 64, 5, 2, NO);
    id s = [dev newSamplerStateWithDescriptor:[MTLSamplerDescriptor new]];
    id f = pipe_(pdesc(@"ftex", 70));
    id<Cmd> c = [queue commandBuffer];
    id<Tex> x = t, y = a;
    for (int k = 0; k < 64; k++) {
        id<Render> e = [c renderCommandEncoderWithDescriptor:pass(y, 0, 0, 0, 1)];
        [e setRenderPipelineState:f];
        [e setVertexBuffer:quad offset:0 atIndex:16];
        [e setVertexBytes:&ONE length:sizeof ONE atIndex:1];
        [e setFragmentTexture:x atIndex:0];
        [e setFragmentSamplerState:s atIndex:0];
        [e drawPrimitives:4 vertexStart:0 vertexCount:4];
        [e endEncoding];
        id<Tex> z = x;
        x = y;
        y = z;
    }

    fetch(c, x, 64, 64);
    OK(is(64, 24, 8, 0, 255, 0));
    OK(is(64, 32, 8, 0, 0, 255));
    id<Buf> vis = [dev newBufferWithLength:64 options:0];
    MTLRenderPassDescriptor *r = pass(t, 0, 0, 1, 1);
    r.visibilityResultBuffer = vis;
    c = [queue commandBuffer];
    id<Render> e = [c renderCommandEncoderWithDescriptor:r];
    [e setRenderPipelineState:p];
    [e setVertexBuffer:quad offset:0 atIndex:16];
    [e setVertexBytes:&ONE length:sizeof ONE atIndex:1];
    [e setVisibilityResultMode:2 offset:8];
    [e drawPrimitives:4 vertexStart:0 vertexCount:4];
    [e setVisibilityResultMode:2 offset:16];
    [e drawPrimitives:4 vertexStart:0 vertexCount:3];
    [e setVisibilityResultMode:0 offset:0];
    [e endEncoding];
    [c commit];
    [c waitUntilCompleted];
    uint64_t *n = [vis contents];
    OK(n[0] == 0 && n[1] == 4096 && n[2] > 1900 && n[2] < 2200);
}

static id<Render> subs[8];
static id shared;

static void *part(void *q) {
    @autoreleasepool {
        long k = (long)q;
        id<Render> e = subs[k];
        [e setRenderPipelineState:shared];
        [e setVertexBuffer:quad offset:0 atIndex:16];
        for (int i = 0; i < 1000; i++) {
            Uni u = {{-1 + .25 * k + .125, 0, 0, 0}, .5, .1};
            [e setVertexBytes:&u length:sizeof u atIndex:1];
            [e drawPrimitives:4 vertexStart:0 vertexCount:4];
        }

        [e endEncoding];
    }

    return 0;
}

static void *own(void *q) {
    long k = (long)q;
    for (int i = 0; i < 40; i++)
        @autoreleasepool {
            id<Tex> t = texture(70, 32, 32, 5, 2, NO);
            id<Buf> o = [dev newBufferWithLength:4096 options:0];
            id<Cmd> c = [queue commandBuffer];
            id<Render> e = [c renderCommandEncoderWithDescriptor:pass(t, 0, 0, 1, 1)];
            [e setRenderPipelineState:shared];
            float w[] = {k / 8.f, i / 40.f, 1, 1};
            [e setFragmentBytes:w length:16 atIndex:0];
            [e setVertexBuffer:quad offset:0 atIndex:16];
            [e setVertexBytes:&ONE length:sizeof ONE atIndex:1];
            [e drawPrimitives:4 vertexStart:0 vertexCount:4];
            [e endEncoding];
            id<Blit> b = [c blitCommandEncoder];
            [b copyFromTexture:t
                             sourceSlice:0
                             sourceLevel:0
                            sourceOrigin:(MOrigin){0, 0, 0}
                              sourceSize:(MSize){32, 32, 1}
                                toBuffer:o
                       destinationOffset:0
                  destinationBytesPerRow:128
                destinationBytesPerImage:4096
                                 options:0];
            [b endEncoding];
            [c commit];
            [c waitUntilCompleted];
            uint8_t *p = [o contents];
            int g = i * 255 / 40, r = k * 255 / 8;
            if (p[4000] - r > 1 || r - p[4000] > 1 || p[4001] - g > 1 || g - p[4001] > 1)
                bad++;
        }
    return 0;
}

static void threads(void) {
    pthread_t h[8];
    shared = pipe_(pdesc(@"fcolor", 70));
    id<Tex> t = texture(70, 64, 64, 5, 2, NO);
    id<Cmd> c = [queue commandBuffer];
    id<Many> m = [c parallelRenderCommandEncoderWithDescriptor:pass(t, 0, 0, 1, 1)];
    for (int i = 0; i < 8; i++)
        subs[i] = [m renderCommandEncoder];
    for (long i = 0; i < 8; i++)
        pthread_create(&h[i], 0, part, (void *)i);
    for (int i = 0; i < 8; i++)
        pthread_join(h[i], 0);
    for (int i = 0; i < 8; i++)
        subs[i] = nil;
    [m endEncoding];
    fetch(c, t, 64, 64);
    for (int i = 0; i < 8; i++)
        OK(is(64, i * 8 + 4, 32, 0, 255, 0));
    OK(is(64, 8, 32, 0, 0, 255));
    shared = pipe_(pdesc(@"fconst", 70));
    for (long i = 0; i < 8; i++)
        pthread_create(&h[i], 0, own, (void *)i);
    for (int i = 0; i < 8; i++)
        pthread_join(h[i], 0);
}

static void rest(void) {
    __block int done = 0;
    id<Event> ev = [dev newSharedEvent];
    id<Cmd> c = [queue commandBuffer];
    [c encodeWaitForEvent:ev value:1];
    [c encodeSignalEvent:ev value:2];
    [c addCompletedHandler:^(id<Cmd> x) { done = [x status] == 4; }];
    [c commit];
    usleep(20000);
    OK(!done && [ev signaledValue] == 0);
    [ev setSignaledValue:1];
    [c waitUntilCompleted];
    OK(done && [ev signaledValue] == 2);
    MTLHeapDescriptor *hd = [MTLHeapDescriptor new];
    hd.size = 1 << 20;
    hd.storageMode = 2;
    id<Heap> hp = [dev newHeapWithDescriptor:hd];
    id<Buf> a = [hp newBufferWithLength:700000 options:0x20];
    OK(a && ![hp newBufferWithLength:700000 options:0x20]);
    a = nil;

    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:70
                                                                                 width:16
                                                                                height:16
                                                                             mipmapped:YES];
    d.textureType = 5;
    d.usage = 5;
    d.storageMode = 2;
    id<Tex> q = [dev newTextureWithDescriptor:d];
    c = [queue commandBuffer];
    for (int i = 0; i < 6; i++) {
        MTLRenderPassDescriptor *p = pass(q, i / 5.f, 0, 0, 1);
        p.colorAttachments[0].slice = i;
        p.colorAttachments[0].level = 1;
        [[c renderCommandEncoderWithDescriptor:p] endEncoding];
    }

    id<Tex> v = [q newTextureViewWithPixelFormat:70
                                     textureType:2
                                          levels:(NSRange){1, 1}
                                          slices:(NSRange){4, 1}];
    OK([v width] == 8);
    fetch(c, v, 8, 8);
    OK(is(8, 3, 3, 204, 0, 0));
    for (int i = 0; i < 200; i++)
        @autoreleasepool {
            id<Cmd> k = [queue commandBuffer];
            [k commit];
            [k waitUntilScheduled];
            OK([k status] >= 3);
        }

    NSUInteger before = [dev currentAllocatedSize];
    for (int i = 0; i < 300; i++)
        @autoreleasepool {
            id<Tex> t = texture(70, 512, 512, 5, 2, NO);
            id<Cmd> k = [queue commandBuffer];
            [[k renderCommandEncoderWithDescriptor:pass(t, 0, 0, 0, 0)] endEncoding];
            [k commit];
            if (i % 50 == 49)
                [k waitUntilCompleted];
        }
    @autoreleasepool {
        c = [queue commandBuffer];
        [c commit];
        [c waitUntilCompleted];
    }

    c = nil;
    usleep(20000);
    long more = [dev currentAllocatedSize] - before;
    if (more > 4 << 20) {
        printf("  %ld bytes stay\n", more);
        bad++;
    }
}

static void lists(void) {
    id<Tex> t[4], o = texture(70, 16, 4, 5, 2, NO);
    for (int i = 0; i < 4; i++) {
        t[i] = texture(70, 2, 1, 1, 1, NO);
        uint8_t v[8] = {i + 1, i == 2 ? 9 : 0, 0, 0, i == 0 ? 0 : 255, 255, 255, 255};
        [t[i] replaceRegion:(MRegion) { {0, 0, 0}, {2, 1, 1} }
                mipmapLevel:0
                      slice:0
                  withBytes:v
                bytesPerRow:8
              bytesPerImage:8];
    }

    int swap = getenv("SWAP") != 0;
    if (swap)
        for (int i = 0; i < 5; i++) {
            MTLSamplerDescriptor *d = [MTLSamplerDescriptor new];
            d.minFilter = d.magFilter = i & 1;
            d.sAddressMode = 1 + i / 2;
            [dev newSamplerStateWithDescriptor:d];
        }
    id smp = [dev newSamplerStateWithDescriptor:[MTLSamplerDescriptor new]];
    for (int k = 0; k < 3; k++) {
        int which = swap ? 2 - k : k;
        id<Cmd> c = [queue commandBuffer];
        id<Render> e = [c renderCommandEncoderWithDescriptor:pass(o, 0, 0, 0, 1)];
        [e setRenderPipelineState:pipe_(pdesc(which == 0   ? @"fnear"
                                              : which == 1 ? @"flinear"
                                                           : @"farray",
                                              70))];
        [e setVertexBuffer:quad offset:0 atIndex:16];
        [e setVertexBytes:&ONE length:sizeof ONE atIndex:1];
        for (int i = 0; i < 4; i++)
            [e setFragmentTexture:t[i] atIndex:i];
        [e setFragmentSamplerState:smp atIndex:0];
        [e drawPrimitives:4 vertexStart:0 vertexCount:4];
        [e endEncoding];
        fetch(c, o, 16, 4);
        if (which == 2)
            OK(is(16, 3, 1, 1 + 2 * 2 + 3 * 4 + 4 * 8, 36, 0));
        else {
            int sharp = 1;
            for (int x = 0; x < 16; x++)
                if (px[(16 + x) * 4 + 1] != 0 && px[(16 + x) * 4 + 1] != 255)
                    sharp = 0;
            OK(sharp == (which == 0));
        }
    }
}

static void rows(void) {
    unsigned v[64];
    for (unsigned i = 0; i < 64; i++)
        v[i] = i * i;
    id<Buf> a = [dev newBufferWithLength:1024 options:0],
            b = [dev newBufferWithLength:1024 options:0],
            n = [dev newBufferWithLength:16 options:0];
    memcpy((char *)[a contents] + 256, v, 256);
    for (int i = 0; i < 64; i++)
        ((unsigned *)[b contents])[i] = 1000 + i;
    MTLTextureDescriptor *d = [MTLTextureDescriptor new];
    d.textureType = 9;
    d.pixelFormat = 53;
    d.width = 64;
    d.height = 1;
    d.usage = 1;
    id<Tex> x = [a newTextureWithDescriptor:d offset:256 bytesPerRow:256];
    d.usage = 3;
    id<Tex> y = [b newTextureWithDescriptor:d offset:0 bytesPerRow:256],
            z = texture(53, 4, 1, 0x23, 2, NO);
    id p = [dev newComputePipelineStateWithFunction:[lib newFunctionWithName:@"ctexel"] error:0];
    OK(x && y && z && p);
    if (!p)
        return;
    id<Cmd> c = [queue commandBuffer];
    id<Comp> e = [c computeCommandEncoder];
    [e setComputePipelineState:p];
    [e setTexture:x atIndex:0];
    [e setTexture:y atIndex:1];
    [e setTexture:z atIndex:2];
    [e dispatchThreadgroups:(MSize){1, 1, 1} threadsPerThreadgroup:(MSize){64, 1, 1}];
    [e endEncoding];
    id<Blit> l = [c blitCommandEncoder];
    [l copyFromTexture:z
                     sourceSlice:0
                     sourceLevel:0
                    sourceOrigin:(MOrigin){0, 0, 0}
                      sourceSize:(MSize){4, 1, 1}
                        toBuffer:n
               destinationOffset:0
          destinationBytesPerRow:16
        destinationBytesPerImage:16
                         options:0];
    [l endEncoding];
    [c commit];
    [c waitUntilCompleted];
    unsigned *r = [b contents], *s = [n contents], wrong = 0;
    for (unsigned i = 0; i < 64; i++)
        if (r[i] != i * i * 3 + 1000 + i && !wrong++)
            printf("  %u is %u\n", i, r[i]);
    for (unsigned i = 0; i < 4; i++)
        if (s[i] != 480 + 16 * i) {
            printf("  sum %u is %u\n", i, s[i]);
            wrong++;
        }
    OK(!wrong);
}

static void managed(void) {
    unsigned first[1024];
    for (unsigned i = 0; i < 1024; i++)
        first[i] = i * 3;
    id<Buf> b = [dev newBufferWithBytes:first length:4096 options:0x10],
            z = [dev newBufferWithLength:4096 options:0x10];
    OK([b storageMode] == 1);
    unsigned *v = [b contents], *w = [z contents];
    static const unsigned empty[1024];
    OK(!memcmp(v, first, sizeof first));
    OK(!memcmp(w, empty, sizeof empty));
    id fill = [dev newComputePipelineStateWithFunction:[lib newFunctionWithName:@"cfill"] error:0];
    unsigned add = 5, wrong = 0;
    for (int round = 0; round < 3; round++) {
        if (round)
            for (int k = 0; k < 16; k++) {
                for (int i = 0; i < 40; i++)
                    v[256 + k * 40 + i] = first[256 + k * 40 + i] = round * 1000 + k * i;
                [b didModifyRange:(NSRange){(256 + k * 40) * 4, 160}];
            }
        if (round == 2) {
            v[0] = first[0] = 77;
            v[260] = first[260] = 78;
            [b didModifyRange:(NSRange){1040, 4}];
            [b didModifyRange:(NSRange){0, 4}];
        }

        id<Cmd> c = [queue commandBuffer];
        id<Comp> q = [c computeCommandEncoder];
        [q setComputePipelineState:fill];
        [q setBytes:&add length:4 atIndex:1];
        [q setBuffer:b offset:0 atIndex:0];
        [q dispatchThreadgroups:(MSize){16, 1, 1} threadsPerThreadgroup:(MSize){64, 1, 1}];
        [q setBuffer:z offset:0 atIndex:0];
        [q dispatchThreadgroups:(MSize){16, 1, 1} threadsPerThreadgroup:(MSize){64, 1, 1}];
        [q endEncoding];
        id<Blit> x = [c blitCommandEncoder];
        [x synchronizeResource:b];
        [x synchronizeResource:z];
        [x synchronizeResource:[dev newBufferWithLength:16 options:0]];
        [x synchronizeResource:texture(70, 4, 4, 1, 1, NO)];
        [x endEncoding];
        [c commit];
        [c waitUntilCompleted];
        static unsigned zero[1024];
        if (!round)
            memset(zero, 0, 4096);
        for (unsigned i = 0; i < 1024; i++) {
            first[i] = first[i] * 2 + i + add;
            zero[i] = zero[i] * 2 + i + add;
            if ((v[i] != first[i] || w[i] != zero[i]) && !wrong++)
                printf("  round %d, %u: %u and %u, not %u and %u\n", round, i, v[i], w[i], first[i],
                       zero[i]);
        }
    }

    OK(!wrong);
}

typedef struct {
    float dir[3], w;
    int n[3];
    uint16_t h[2];
    uint8_t on;
    uint16_t s;
} Item;

static uint32_t hash(uint32_t x) {
    x ^= x >> 16;
    x *= 0x45d9f3bu;
    x ^= x >> 16;
    return x;
}

static id<Lib> texts_;

static id compute_(NSString *n) {
    NSError *e = nil;
    id f = [texts_ newFunctionWithName:n],
       p = f ? [dev newComputePipelineStateWithFunction:f error:&e] : nil;
    if (!p) {
        printf("  %s: %s\n", [n UTF8String], [[e localizedDescription] UTF8String]);
        bad++;
    }
    return p;
}

static int near(const char *w, int i, const float *a, const float *b, int n) {
    for (int k = 0; k < n; k++)
        if (!(fabsf(a[k] - b[k]) <= 1e-4f * fmaxf(1, fabsf(b[k])))) {
            printf("  %s %d.%d is %g, not %g\n", w, i, k, a[k], b[k]);
            return 0;
        }
    return 1;
}

static void nothing(void) {
    id<Buf> b = [dev newBufferWithLength:80 options:0];
    float *f = [b contents];
    for (int i = 0; i < 20; i++)
        f[i] = 7;
    id<Cmd> c = [queue commandBuffer];
    id<Comp> e = [c computeCommandEncoder];
    [e setComputePipelineState:
            [dev newComputePipelineStateWithFunction:[lib newFunctionWithName:@"cnone"] error:0]];
    [e setBuffer:b offset:0 atIndex:0];
    [e setSamplerState:[dev newSamplerStateWithDescriptor:[MTLSamplerDescriptor new]] atIndex:0];
    [e dispatchThreadgroups:(MSize){1, 1, 1} threadsPerThreadgroup:(MSize){1, 1, 1}];
    [e endEncoding];
    [c commit];
    [c waitUntilCompleted];
    OK([c status] == 4);
    for (int i = 0; i < 20; i++)
        if (i % 4 < 3 ? f[i] != 0 : f[i] != 0 && f[i] != 1) {
            printf("  value %d is %g\n", i, f[i]);
            OK(0);
        }
}

static void texts(void) {
    NSError *e = nil;
    NSString *s = [NSString stringWithContentsOfFile:@"text.metal" encoding:4 error:&e];
    texts_ = [dev newLibraryWithSource:s options:nil error:&e];
    if (!texts_) {
        printf("FAIL %s\n", [[e localizedDescription] UTF8String]);
        bad++;
        return;
    }

    OK([[texts_ functionNames] count] == 8);

    static uint8_t in[4096];
    for (int i = 0; i < 4096; i++)
        in[i] = i * 37 + 11 + i / 256;

    struct {
        unsigned at[4], size[4], step[2], pad[2];
    } q = {{1, 2, 3}, {5, 4, 3}, {8, 48}};

    id<Buf> b = [dev newBufferWithBytes:in length:4096 options:0],
            none = [dev newBufferWithLength:4096 options:0];
    NSString *names[] = {@"volume4", @"volume2", @"flat1"};
    int format[] = {70, 30, 10}, size[] = {4, 2, 1};
    for (int k = 0; k < 3; k++) {
        int n = size[k], deep = k < 2 ? 8 : 1;
        if (k == 2)
            q.size[2] = 1;
        MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:format[k]
                                                                                     width:8
                                                                                    height:8
                                                                                 mipmapped:NO];
        d.textureType = k < 2 ? 7 : 2;
        d.depth = deep;
        d.usage = 3;
        d.storageMode = 2;
        id<Tex> t = [dev newTextureWithDescriptor:d];
        MSize all = {8, 8, deep};
        id p = compute_(names[k]);
        if (!p)
            continue;
        id<Cmd> c = [queue commandBuffer];
        id<Blit> x = [c blitCommandEncoder];
        [x copyFromBuffer:none
                   sourceOffset:0
              sourceBytesPerRow:8 * n
            sourceBytesPerImage:64 * n
                     sourceSize:all
                      toTexture:t
               destinationSlice:0
               destinationLevel:0
              destinationOrigin:(MOrigin){0, 0, 0}
                        options:0];
        [x endEncoding];
        id<Comp> w = [c computeCommandEncoder];
        [w setComputePipelineState:p];
        [w setBytes:&q length:sizeof q atIndex:0];
        [w setBuffer:b offset:0 atIndex:1];
        [w setTexture:t atIndex:0];
        [w dispatchThreadgroups:(MSize){2, 1, 1} threadsPerThreadgroup:(MSize){4, 8, 4}];
        [w endEncoding];
        x = [c blitCommandEncoder];
        [x copyFromTexture:t
                         sourceSlice:0
                         sourceLevel:0
                        sourceOrigin:(MOrigin){0, 0, 0}
                          sourceSize:all
                            toBuffer:back
                   destinationOffset:0
              destinationBytesPerRow:8 * n
            destinationBytesPerImage:64 * n
                             options:0];
        [x endEncoding];
        [c commit];
        [c waitUntilCompleted];
        uint8_t *o = [back contents];
        int wrong = 0;
        for (int z = 0; z < deep; z++)
            for (int y = 0; y < 8; y++)
                for (int i = 0; i < 8; i++)
                    for (int j = 0; j < n; j++) {
                        unsigned u = i - 1, v = y - 2, r = k < 2 ? z - 3 : 0;
                        int want = u < 5 && v < 4 && r < q.size[2]
                                       ? in[(r * 48 + v * 8 + u) * n + j]
                                       : 0,
                            is = o[((z * 8 + y) * 8 + i) * n + j];
                        if (is != want && !wrong++)
                            printf("  %s at %d,%d,%d.%d: %d, not %d\n", [names[k] UTF8String], i, y,
                                   z, j, is, want);
                    }
        OK(!wrong);
    }

    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:70
                                                                                 width:4
                                                                                height:4
                                                                             mipmapped:NO];
    d.textureType = 7;
    d.depth = 4;
    d.usage = 1;
    d.storageMode = 1;
    id<Tex> t = [dev newTextureWithDescriptor:d];
    [t replaceRegion:(MRegion) { {0, 0, 0}, {4, 4, 4} }
          mipmapLevel:0
                slice:0
            withBytes:in
          bytesPerRow:16
        bytesPerImage:64];
    id nearest = [dev newSamplerStateWithDescriptor:[MTLSamplerDescriptor new]];
    id<Buf> o = [dev newBufferWithLength:4096 options:0];
    id<Cmd> c = [queue commandBuffer];
    id<Comp> w = [c computeCommandEncoder];
    [w setComputePipelineState:compute_(@"average")];
    [w setTexture:t atIndex:0];
    [w setSamplerState:nearest atIndex:0];
    [w setBuffer:o offset:0 atIndex:0];
    [w dispatchThreadgroups:(MSize){4, 1, 1} threadsPerThreadgroup:(MSize){16, 1, 1}];
    [w endEncoding];
    [c commit];
    [c waitUntilCompleted];
    for (int i = 0; i < 64; i++) {
        float v[4];
        for (int k = 0; k < 4; k++)
            v[k] = in[i * 4 + k] / 255.f + (k == 3 ? 404 : 0);
        if (!near("average", i, (float *)[o contents] + i * 4, v, 4)) {
            bad++;
            break;
        }
    }

    Item a[8];
    for (int i = 0; i < 8; i++)
        a[i] = (Item){{i * .5f - 1, 2 - i * .25f, i * i * .1f},
                      .15f * i + .1f,
                      {i % 4, 3 - i % 3, i * 1237 - 4000},
                      {0x3800 + i * 16, 0x3c00 - i * 512},
                      i & 1,
                      i * 40};
    OK(sizeof(Item) == 36);
    float m[16];
    for (int i = 0; i < 16; i++)
        m[i] = i * .25f - 1.3f;
    id<Buf> ib = [dev newBufferWithBytes:a length:sizeof a options:0];
    c = [queue commandBuffer];
    w = [c computeCommandEncoder];
    [w setComputePipelineState:compute_(@"numbers")];
    [w setBuffer:ib offset:0 atIndex:0];
    [w setBuffer:o offset:0 atIndex:1];
    [w setBytes:m length:sizeof m atIndex:2];
    [w dispatchThreadgroups:(MSize){1, 1, 1} threadsPerThreadgroup:(MSize){8, 1, 1}];
    [w endEncoding];
    [c commit];
    [c waitUntilCompleted];
    for (int i = 0; i < 8; i++) {
        Item *x = a + i;
        float *r = x->dir, v[8][4], u[5] = {1, 2, 3, 4}, part = .5f * x->w;
        for (int k = 0; k < 4; k++)
            v[0][k] = m[k] * r[0] + m[4 + k] * r[1] + m[8 + k] * r[2] + m[12 + k];
        v[1][0] = r[0];
        v[1][1] = -r[1];
        v[1][2] = r[2];
        v[1][3] = sqrtf(r[0] * r[0] + r[1] * r[1] + r[2] * r[2]);
        v[2][0] = x->n[0] == 0 ? 0 : part;
        v[2][1] = x->n[2] % 7;
        v[2][2] = x->n[2] / -3;
        v[2][3] = x->n[2] >> 2;
        v[3][0] = (r[0] + r[1] + r[2]) * 2;
        v[3][1] = x->n[0] > x->n[1] ? x->n[0] : x->n[1];
        v[3][2] = fminf(fmaxf(x->w, .25f), .75f);
        v[3][3] = (x->on && x->s > 100) || x->n[0] == 3 ? 1 : -1;
        uint32_t h = hash(x->n[2]);
        __fp16 hx, hy;
        memcpy(&hx, x->h, 2);
        memcpy(&hy, x->h + 1, 2);
        v[4][0] = h & 0xffff;
        v[4][1] = h >> 16;
        v[4][2] = (float)hx + .5f;
        v[4][3] = fminf(fmaxf(hy, 0), 1);
        u[2] = 1;
        u[0] = 2;
        u[3] += u[i & 3];
        u[1] *= 3;
        u[2] *= 3;
        memcpy(v[5], u, 16);
        v[6][0] = floorf(x->w * 10);
        v[6][1] = x->w - floorf(x->w);
        v[6][2] = -x->w;
        v[6][3] = x->on ? 2 : 1;
        int left = x->n[1] + 2, turns = 0;
        do {
            left -= 1;
            ++turns;
        } while (left > 0);
        while (1) {
            if (turns-- <= 1)
                break;
            left += turns;
        }

        v[7][0] = left;
        v[7][1] = !x->on;
        v[7][2] = ~x->n[0];
        v[7][3] = m[1] * r[0] + m[5] * r[1] + m[9] * r[2];
        for (int k = 0; k < 8; k++)
            if (!near("numbers", i * 10 + k, (float *)[o contents] + (i * 8 + k) * 4, v[k], 4))
                bad++;
    }

    id<Buf> n = [dev newBufferWithLength:64 options:0];
    memset([n contents], 0, 64);
    c = [queue commandBuffer];
    w = [c computeCommandEncoder];
    [w setComputePipelineState:compute_(@"together")];
    [w setBuffer:n offset:0 atIndex:0];
    [w setBuffer:o offset:0 atIndex:1];
    [w dispatchThreadgroups:(MSize){4, 1, 1} threadsPerThreadgroup:(MSize){16, 1, 1}];
    [w endEncoding];
    [c commit];
    [c waitUntilCompleted];
    unsigned sum = 0, *r = [o contents], *count = [n contents];
    for (unsigned g = 0; g < 4; g++)
        for (unsigned i = 0; i < 16; i++) {
            sum += i * i + g;
            if (r[g * 16 + i] != (15 - i) * (15 - i) + g) {
                printf("  together %u.%u: %u\n", g, i, r[g * 16 + i]);
                bad++;
            }
        }
    OK(count[0] == sum && count[1] == 228);

    uint8_t white[] = {255, 255, 255, 255};
    id<Tex> one = texture(70, 1, 1, 1, 1, NO), pic = texture(70, 64, 64, 5, 2, NO);
    [one replaceRegion:(MRegion) { {0, 0, 0}, {1, 1, 1} }
           mipmapLevel:0
                 slice:0
             withBytes:white
           bytesPerRow:4
         bytesPerImage:4];
    MTLRenderPipelineDescriptor *pd = [MTLRenderPipelineDescriptor new];
    pd.vertexFunction = [texts_ newFunctionWithName:@"corner"];
    pd.fragmentFunction = [texts_ newFunctionWithName:@"paint"];
    pd.colorAttachments[0].pixelFormat = 70;

    struct {
        float x, y, size, pad;
    } shapes[] = {{-.5, 0, .4}, {.5, 0, .4}};

    float cut = .4;
    c = [queue commandBuffer];
    id<Render> g = [c renderCommandEncoderWithDescriptor:pass(pic, 0, 0, 1, 1)];
    [g setRenderPipelineState:pipe_(pd)];
    [g setVertexBytes:shapes length:sizeof shapes atIndex:0];
    [g setFragmentTexture:one atIndex:0];
    [g setFragmentSamplerState:nearest atIndex:0];
    [g setFragmentBytes:&cut length:4 atIndex:0];
    [g drawPrimitives:4 vertexStart:0 vertexCount:4 instanceCount:2 baseInstance:0];
    [g endEncoding];
    fetch(c, pic, 64, 64);
    OK(is(64, 16, 32, 255, 0, 0));
    OK(is(64, 5, 21, 255, 0, 0));
    OK(is(64, 48, 32, 0, 255, 0));
    OK(is(64, 37, 21, 0, 0, 255));
    OK(is(64, 32, 2, 0, 0, 255));

    e = nil;
    id<Lib> l = [dev newLibraryWithSource:@"kernel void a(device int *b [[buffer(0)]]) {\n"
                                           "  b[0] = nothing;\n"
                                           "}"
                                  options:nil
                                    error:&e];
    OK(!l && e &&
       [[e localizedDescription]
           containsString:@"program_source:2: error: use of undeclared identifier 'nothing'"]);
    __block int good = 0;
    [dev newLibraryWithSource:s
                      options:nil
            completionHandler:^(id<Lib> l, NSError *e) { good += l && !e; }];
    [dev newLibraryWithSource:@"kernel"
                      options:nil
            completionHandler:^(id<Lib> l, NSError *e) { good += !l && e; }];
    for (int i = 0; i < 500 && good < 2; i++)
        usleep(1000);
    OK(good == 2);
    texts_ = nil;
}

enum { KW = 840, KH = 1020 };

static id<Tex> big(NSUInteger f, NSUInteger usage, int n) {
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:f
                                                                                 width:KW
                                                                                height:KH
                                                                             mipmapped:NO];
    d.usage = usage;
    d.storageMode = 2;
    if (n > 1) {
        d.textureType = 4;
        d.sampleCount = n;
    }
    return [dev newTextureWithDescriptor:d];
}

static void keeps(void) {
    NSError *e = nil;
    id<Lib> was = lib;
    lib = [dev
        newLibraryWithSource:
            @"#include <metal_stdlib>\n"
             "using namespace metal; struct V { float4 p [[position]]; float2 uv; }; vertex V "
             "kv(uint i [[vertex_id]]) { V o; float2 q = float2(i == 1 ? 3 : -1, i == 2 ? 3 : -1); "
             "o.p = float4(q, q.x * .1 + .3, 1); o.uv = float2(q.x + 1, 1 - q.y) / 2; return o; }"
             "fragment float4 kf(V v [[stage_in]]) { return float4(v.uv.x * .8 + .1, v.uv.y * .8 + "
             ".1, .5, 1); } fragment float4 kr(V v [[stage_in]], texture2d<float> t "
             "[[texture(0)]]) { return t.read(uint2(v.p.xy)); } fragment float4 kd(V v "
             "[[stage_in]], depth2d<float> t [[texture(0)]]) { return "
             "float4(t.read(uint2(v.p.xy)), 0, 0, 1); }"
                     options:nil
                       error:&e];
    OK(lib);
    if (!lib) {
        lib = was;
        return;
    }
    id (^make)(NSString *, NSUInteger, NSUInteger, int, BOOL) =
        ^id(NSString *f, NSUInteger c, NSUInteger d, int n, BOOL add) {
            MTLRenderPipelineDescriptor *p = [MTLRenderPipelineDescriptor new];
            p.vertexFunction = [lib newFunctionWithName:@"kv"];
            p.fragmentFunction = [lib newFunctionWithName:f];
            p.colorAttachments[0].pixelFormat = c;
            p.depthAttachmentPixelFormat = d;
            p.sampleCount = n;
            if (add) {
                p.colorAttachments[0].blendingEnabled = YES;
                p.colorAttachments[0].sourceRGBBlendFactor = 1;
                p.colorAttachments[0].destinationRGBBlendFactor = 1;
            }

            return pipe_(p);
        };
    id<Tex> out = big(125, 5, 1);
    id<Buf> mem = [dev newBufferWithLength:KW * KH * 16 options:0];
    id show = make(@"kr", 125, 0, 1, NO), shown = make(@"kd", 125, 0, 1, NO);
    const float *m = [mem contents];
    void (^see)(id<Cmd>, id<Tex>, id) = ^(id<Cmd> c, id<Tex> t, id p) {
        id<Render> r = [c renderCommandEncoderWithDescriptor:pass(out, 0, 0, 0, 0)];
        [r setRenderPipelineState:p];
        [r setFragmentTexture:t atIndex:0];
        [r drawPrimitives:3 vertexStart:0 vertexCount:3];
        [r endEncoding];
        id<Blit> b = [c blitCommandEncoder];
        [b copyFromTexture:out
                         sourceSlice:0
                         sourceLevel:0
                        sourceOrigin:(MOrigin){0, 0, 0}
                          sourceSize:(MSize){KW, KH, 1}
                            toBuffer:mem
                   destinationOffset:0
              destinationBytesPerRow:KW * 16
            destinationBytesPerImage:KW * KH * 16
                             options:0];
        [b endEncoding];
        [c commit];
        [c waitUntilCompleted];
    };

    static const NSUInteger F[] = {115, 92, 80};
    for (int i = 0; i < 3; i++)
        for (int n = 1; n <= 4; n += 3)
            for (int load = 0; load < 2; load++)
                @autoreleasepool {
                    id<Tex> t = big(F[i], 5, n), one = n > 1 ? big(F[i], 5, 1) : t;
                    id p = make(@"kf", F[i], 0, n, NO), q = make(@"kf", F[i], 0, n, YES);
                    id<Cmd> c = [queue commandBuffer];
                    MTLRenderPassDescriptor *a = pass(t, 0, 0, 0, 0);
                    a.colorAttachments[0].storeAction = n > 1 ? 2 : 0;
                    a.colorAttachments[0].resolveTexture = n > 1 ? one : nil;
                    id<Render> r = [c renderCommandEncoderWithDescriptor:a];
                    [r setRenderPipelineState:p];
                    [r drawPrimitives:3 vertexStart:0 vertexCount:3];
                    [r endEncoding];
                    a.colorAttachments[0].loadAction = load;
                    r = [c renderCommandEncoderWithDescriptor:a];
                    [r setRenderPipelineState:q];
                    [r setScissorRect:(MCut){0, 0, KW, KH}];
                    [r drawPrimitives:3 vertexStart:0 vertexCount:3];
                    [r endEncoding];
                    see(c, one, show);
                    int w = 0;
                    for (int y = 0; y < KH; y++)
                        for (int x = 0; x < KW; x++) {
                            const float *v = m + (y * KW + x) * 4;
                            float g = 2 * ((x + .5f) / KW * .8f + .1f);
                            if (F[i] == 80 && g > 1)
                                g = 1;
                            if (!(fabsf(v[0] - g) < .04f))
                                w++;
                        }
                    if (w)
                        printf("format %lu, %d samples, load action %d: %d of %d pixels lost\n",
                               F[i], n, load, w, KW * KH);
                    OK(!w);
                }
    @autoreleasepool {
        id<Tex> d = big(252, 5, 1), t = big(80, 5, 1);
        MTLRenderPassDescriptor *a = pass(t, 0, 0, 0, 0);
        a.depthAttachment.texture = d;
        a.depthAttachment.loadAction = 2;
        a.depthAttachment.clearDepth = 1;
        a.depthAttachment.storeAction = 0;
        id p = make(@"kf", 80, 252, 1, NO);
        MTLDepthStencilDescriptor *s = [MTLDepthStencilDescriptor new];
        s.depthCompareFunction = 1;
        s.depthWriteEnabled = YES;
        id<Cmd> c = [queue commandBuffer];
        id<Render> r = [c renderCommandEncoderWithDescriptor:a];
        [r setRenderPipelineState:p];
        [r setDepthStencilState:[dev newDepthStencilStateWithDescriptor:s]];
        [r drawPrimitives:3 vertexStart:0 vertexCount:3];
        [r endEncoding];
        see(c, d, shown);
        int w = 0;
        for (int y = 0; y < KH; y++)
            for (int x = 0; x < KW; x++)
                if (!(fabsf(m[(y * KW + x) * 4] - (((x + .5f) / KW * 2 - 1) * .1f + .3f)) < .01f))
                    w++;
        if (w)
            printf("depth: %d pixels lost\n", w);
        OK(!w);
    }

    static const NSUInteger G[] = {10, 25, 55, 70, 80, 90, 92, 115, 252};
    for (int i = 0; i < 9; i++)
        for (int use = 1; use < 8; use += 2)
            @autoreleasepool {
                BOOL z = G[i] == 252;
                if (z && use & 2)
                    continue;
                for (int k = 0; k < 4; k++)
                    @autoreleasepool {
                        MTLTextureDescriptor *d =
                            [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:G[i]
                                                                               width:300
                                                                              height:200
                                                                           mipmapped:NO];
                        d.usage = 5;
                        d.storageMode = 2;
                        id<Tex> t = [dev newTextureWithDescriptor:d];
                        id<Cmd> c = [queue commandBuffer];
                        MTLRenderPassDescriptor *a = pass(z ? nil : t, 1, 1, 1, 1);
                        if (z) {
                            a.depthAttachment.texture = t;
                            a.depthAttachment.loadAction = 2;
                            a.depthAttachment.clearDepth = .7;
                            a.depthAttachment.storeAction = 1;
                        }

                        [[c renderCommandEncoderWithDescriptor:a] endEncoding];
                        [c commit];
                        [c waitUntilCompleted];
                    }
                usleep(3000);
                MTLTextureDescriptor *d =
                    [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:G[i]
                                                                       width:300
                                                                      height:200
                                                                   mipmapped:NO];
                d.usage = use;
                d.storageMode = 2;
                id<Tex> t = [dev newTextureWithDescriptor:d];
                see([queue commandBuffer], t, z ? shown : show);
                int w = 0;
                for (int y = 0; y < 200; y++)
                    for (int x = 0; x < 300; x++)
                        if (m[(y * KW + x) * 4] != 0)
                            w++;
                if (w)
                    printf("new picture, format %lu, usage %d: %d of 60000 pixels are old\n", G[i],
                           use, w);
                OK(!w);
            }
    for (int k = 0; k < 4; k++)
        @autoreleasepool {
            id<Buf> b = [dev newBufferWithLength:300001 options:0x20];
            id<Cmd> c = [queue commandBuffer];
            id<Blit> e2 = [c blitCommandEncoder];
            [e2 fillBuffer:b range:(NSRange){0, 300000} value:0xab];
            [e2 endEncoding];
            [c commit];
            [c waitUntilCompleted];
        }
    @autoreleasepool {
        usleep(3000);
        id<Buf> b = [dev newBufferWithLength:300001 options:0x20];
        id<Cmd> c = [queue commandBuffer];
        id<Blit> e2 = [c blitCommandEncoder];
        [e2 copyFromBuffer:b sourceOffset:0 toBuffer:mem destinationOffset:0 size:300000];
        [e2 endEncoding];
        [c commit];
        [c waitUntilCompleted];
        const uint8_t *q = [mem contents];
        int w = 0;
        for (int i = 0; i < 300000; i++)
            w += q[i] != 0;
        if (w)
            printf("new private buffer: %d of 300000 bytes are old\n", w);
        OK(!w);
    }

    static const struct {
        NSUInteger f, kind, w, h, d, layers, mips, n, block, bytes;
    } P[] = {{70, 2, 256, 256, 1, 1, 9, 1, 1, 4},   {10, 2, 1024, 1024, 1, 1, 1, 1, 1, 1},
             {152, 3, 256, 128, 1, 5, 9, 1, 4, 16}, {130, 5, 64, 64, 1, 1, 7, 1, 4, 8},
             {115, 7, 32, 48, 20, 1, 4, 1, 1, 8},   {152, 2, 2048, 2048, 1, 1, 1, 1, 4, 16}};

    for (int i = 0; i < 6; i++)
        for (int store = 0; store < 3; store++)
            @autoreleasepool {
                __typeof__(P[0]) q = P[i];
                int faces = q.kind == 5 ? 6 : q.layers, w = 0;
                id<Tex> (^one)(void) = ^id<Tex>(void) {
                    MTLTextureDescriptor *d = [MTLTextureDescriptor new];
                    d.textureType = q.kind;
                    d.pixelFormat = q.f;
                    d.width = q.w;
                    d.height = q.h;
                    d.depth = q.d;
                    d.arrayLength = q.layers;
                    d.mipmapLevelCount = q.mips;
                    d.usage = 1;
                    d.storageMode = store;
                    return [dev newTextureWithDescriptor:d];
                };

                id<Buf> full = [dev newBufferWithLength:4 << 20 options:0];
                memset([full contents], 0xcd, 4 << 20);
                for (int round = 0; round < 5; round++)
                    @autoreleasepool {
                        id<Tex> t = one();
                        int last = round == 4;
                        id<Buf> got = last ? [dev newBufferWithLength:6 << 20 options:0] : full;
                        if (last)
                            memset([got contents], 0x11, 6 << 20);
                        if (last && store < 2) {
                            uint8_t px[256];
                            memset(px, 0xff, 256);
                            [t replaceRegion:(MRegion) { {0, 0, 0}, {q.block, q.block, 1} }
                                  mipmapLevel:0
                                        slice:0
                                    withBytes:px
                                  bytesPerRow:q.bytes
                                bytesPerImage:0];
                        }

                        id<Cmd> c = [queue commandBuffer];
                        id<Blit> b = [c blitCommandEncoder];
                        NSUInteger at = 0;
                        for (NSUInteger l = 0; l < q.mips; l++)
                            for (int f = 0; f < faces; f++) {
                                NSUInteger x = q.w >> l ?: 1, y = q.h >> l ?: 1, z = q.d >> l ?: 1,
                                           row = (x + q.block - 1) / q.block * q.bytes,
                                           pic = (y + q.block - 1) / q.block * row;
                                if (last)
                                    [b copyFromTexture:t
                                                     sourceSlice:f
                                                     sourceLevel:l
                                                    sourceOrigin:(MOrigin){0, 0, 0}
                                                      sourceSize:(MSize){x, y, z}
                                                        toBuffer:got
                                               destinationOffset:at
                                          destinationBytesPerRow:row
                                        destinationBytesPerImage:pic
                                                         options:0];
                                else
                                    [b copyFromBuffer:full
                                               sourceOffset:0
                                          sourceBytesPerRow:row
                                        sourceBytesPerImage:pic
                                                 sourceSize:(MSize){x, y, z}
                                                  toTexture:t
                                           destinationSlice:f
                                           destinationLevel:l
                                          destinationOrigin:(MOrigin){0, 0, 0}
                                                    options:0];
                                at += pic * z;
                            }
                        [b endEncoding];
                        [c commit];
                        [c waitUntilCompleted];
                        usleep(1000);
                        if (last) {
                            const uint8_t *m = [got contents];
                            for (NSUInteger k = 0; k < at; k++)
                                w += m[k] != (k < q.bytes && store < 2 ? 0xff : 0);
                            if (w)
                                printf("picture %d, storage %d: %d of %lu bytes are old\n", i,
                                       store, w, at);
                        }
                    }
                OK(!w);
                usleep(2000);
            }
    lib = was;
}

int main(void) {
    @autoreleasepool {
        start();
        printf("%s, %lu MB, families Mac2 %d Common3 %d Apple7 %d\n", [[dev name] UTF8String],
               [dev recommendedMaxWorkingSetSize] >> 20, [dev supportsFamily:2002],
               [dev supportsFamily:3003], [dev supportsFamily:1007]);
        tri = [dev newBufferWithBytes:TRI length:sizeof TRI options:0x10];
        quad = [dev newBufferWithBytes:QUAD length:sizeof QUAD options:0x10];
        back = [dev newBufferWithLength:1 << 18 options:0];
    }

    static const struct {
        const char *n;
        void (*f)(void);
    } T[] = {{"triangle", triangle},
             {"sampling", sampling},
             {"depth and stencil", depth},
             {"multisampling", samples},
             {"formats", formats},
             {"mipmaps", mips},
             {"compute and copies", compute},
             {"instances, indirect, counting", draws},
             {"threads", threads},
             {"events, heaps, views, memory", rest},
             {"textures that are not there", nothing},
             {"managed buffers", managed},
             {"arrays and samplers in shaders", lists},
             {"buffers as textures", rows},
             {"shaders from text", texts},
             {"what stays in memory", keeps}};

    unsigned only = getenv("ONLY") ? atoi(getenv("ONLY")) : 0;
    for (unsigned i = 0; i < sizeof T / sizeof *T; i++)
        if (!only || only >> i & 1) {
            int was = bad;
            double t = CACurrentMediaTime();
            @autoreleasepool {
                T[i].f();
            }
            printf("%s %s (%.0f ms)\n", bad == was ? "ok  " : "BAD ", T[i].n,
                   (CACurrentMediaTime() - t) * 1e3);
            fflush(0);
        }
    printf(bad ? "metal: %d problems\n" : "metal ok\n", bad);
    return bad ? 1 : 0;
}
