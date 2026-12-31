#include "metal.h"

#define SIDE 64
#define DEPTH 252
#define FLOATS 55

static const Vtx QUAD[] = {{-1, 1, {0, 255, 0, 255}},
                           {-1, -1, {0, 255, 0, 255}},
                           {1, 1, {0, 255, 0, 255}},
                           {1, -1, {0, 255, 0, 255}}};
static id<Buf> quad, back;
static id paint, show, stage;

static id<Tex> target(NSUInteger format, NSUInteger usage, int samples) {
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:format
                                                                                 width:SIDE
                                                                                height:SIDE
                                                                             mipmapped:NO];
    d.usage = usage;
    d.storageMode = usage & 1 && samples == 1 ? 0 : 2;
    d.sampleCount = samples;
    d.textureType = samples > 1 ? 4 : 2;
    return [dev newTextureWithDescriptor:d];
}

static void quad_with(id<Render> e, float r, float g, float b, MCut cut) {
    Uni whole = {{0, 0, 0, 0}, .25, 1};
    float color[4] = {r, g, b, 1};
    [e setRenderPipelineState:paint];
    [e setScissorRect:cut];
    [e setVertexBuffer:quad offset:0 atIndex:16];
    [e setVertexBytes:&whole length:sizeof whole atIndex:1];
    [e setFragmentBytes:color length:16 atIndex:0];
    [e drawPrimitives:4 vertexStart:0 vertexCount:4];
}

static void copy_of(id<Render> e, id<Tex> from, MCut cut) {
    Uni whole = {{0, 0, 0, 0}, .25, 1};
    [e setRenderPipelineState:show];
    [e setScissorRect:cut];
    [e setVertexBuffer:quad offset:0 atIndex:16];
    [e setVertexBytes:&whole length:sizeof whole atIndex:1];
    [e setFragmentTexture:from atIndex:0];
    [e drawPrimitives:4 vertexStart:0 vertexCount:4];
}

static const MCut ALL = {0, 0, SIDE, SIDE}, LEFT = {0, 0, SIDE / 2, SIDE},
                  RIGHT = {SIDE / 2, 0, SIDE / 2, SIDE};

static void to_buffer(id<Blit> b, id<Tex> t, NSUInteger at) {
    [b copyFromTexture:t
                     sourceSlice:0
                     sourceLevel:0
                    sourceOrigin:(MOrigin){0, 0, 0}
                      sourceSize:(MSize){SIDE, SIDE, 1}
                        toBuffer:back
               destinationOffset:at * SIDE * SIDE * 4
          destinationBytesPerRow:SIDE * 4
        destinationBytesPerImage:SIDE * SIDE * 4
                         options:0];
}

static void to_texture(id<Blit> b, id<Tex> from, id<Tex> to, MSize size, MOrigin at) {
    [b copyFromTexture:from
              sourceSlice:0
              sourceLevel:0
             sourceOrigin:(MOrigin){0, 0, 0}
               sourceSize:size
                toTexture:to
         destinationSlice:0
         destinationLevel:0
        destinationOrigin:at];
}

static int pixel(NSUInteger picture, int x, int y, int r, int g, int b) {
    uint8_t *p = (uint8_t *)[back contents] + ((picture * SIDE + y) * SIDE + x) * 4;
    int wanted[] = {r, g, b};
    for (int i = 0; i < 3; i++)
        if (p[i] - wanted[i] > 2 || wanted[i] - p[i] > 2) {
            printf("  picture %lu at %d,%d is %d %d %d, not %d %d %d\n", picture, x, y, p[0], p[1],
                   p[2], r, g, b);
            return 0;
        }
    return 1;
}

static void finish(id<Cmd> c) {
    [c commit];
    [c waitUntilCompleted];
    OK([c status] == 4);
}

static void turns(void) {
    id<Tex> a = target(70, 5, 1), b = target(70, 5, 1);
    for (int k = 0; k < 3; k++) {
        id<Cmd> c = [queue commandBuffer];
        id<Render> e = [c renderCommandEncoderWithDescriptor:pass(a, 1, 0, 0, 1)];
        quad_with(e, 0, 1, 0, LEFT);
        [e endEncoding];
        e = [c renderCommandEncoderWithDescriptor:pass(b, 0, 0, 1, 1)];
        copy_of(e, a, ALL);
        [e endEncoding];
        MTLRenderPassDescriptor *again = pass(a, 0, 0, 0, 1);
        again.colorAttachments[0].loadAction = 1;
        e = [c renderCommandEncoderWithDescriptor:again];
        copy_of(e, b, RIGHT);
        [e endEncoding];
        id<Blit> x = [c blitCommandEncoder];
        to_buffer(x, a, 0);
        to_buffer(x, b, 1);
        [x endEncoding];
        finish(c);
        for (int p = 0; p < 2; p++) {
            OK(pixel(p, 5, 30, 0, 255, 0));
            OK(pixel(p, 60, 30, 255, 0, 0));
        }
    }
}

static void both_ways(void) {
    id<Tex> a = target(70, 5, 1), b = target(70, 5, 1);
    id<Cmd> c = [queue commandBuffer];
    [[c renderCommandEncoderWithDescriptor:pass(a, 1, 0, 0, 1)] endEncoding];
    [[c renderCommandEncoderWithDescriptor:pass(b, 0, 0, 1, 1)] endEncoding];
    MSize half = {SIDE / 2, SIDE, 1}, quarter = {SIDE / 4, SIDE, 1};
    id<Blit> x = [c blitCommandEncoder];
    to_texture(x, a, b, half, (MOrigin){0, 0, 0});
    to_texture(x, b, a, quarter, (MOrigin){SIDE / 2, 0, 0});
    to_texture(x, b, b, quarter, (MOrigin){SIDE / 2, 0, 0});
    to_buffer(x, a, 0);
    to_buffer(x, b, 1);
    [x endEncoding];
    id<Render> e = [c renderCommandEncoderWithDescriptor:pass(b, 0, 1, 0, 1)];
    copy_of(e, a, LEFT);
    [e endEncoding];
    x = [c blitCommandEncoder];
    to_buffer(x, b, 2);
    [x endEncoding];
    finish(c);
    OK(pixel(0, 5, 5, 255, 0, 0) && pixel(0, 40, 5, 255, 0, 0));
    OK(pixel(1, 5, 5, 255, 0, 0) && pixel(1, 40, 5, 255, 0, 0) && pixel(1, 60, 5, 0, 0, 255));
    OK(pixel(2, 5, 5, 255, 0, 0) && pixel(2, 60, 5, 0, 255, 0));
}

static void read_while_drawn_on(void) {
    id<Tex> a = target(70, 5, 1), b = target(70, 5, 1);
    for (int k = 0; k < 4; k++) {
        id<Cmd> c = [queue commandBuffer];
        id<Render> e = [c renderCommandEncoderWithDescriptor:pass(a, 1, 0, 0, 1)];
        quad_with(e, 0, 1, 0, LEFT);
        [e textureBarrier];
        quad_with(e, 0, 0, 1, (MCut){0, 0, 8, 8});
        copy_of(e, a, (MCut){60, 60, 2, 2});
        [e endEncoding];
        e = [c renderCommandEncoderWithDescriptor:pass(b, 0, 0, 0, 1)];
        copy_of(e, a, ALL);
        [e endEncoding];
        id<Blit> x = [c blitCommandEncoder];
        to_buffer(x, b, 0);
        [x endEncoding];
        finish(c);
        OK(pixel(0, 20, 30, 0, 255, 0) && pixel(0, 50, 30, 255, 0, 0) && pixel(0, 3, 3, 0, 0, 255));
    }
}

static void by_the_processor(void) {
    static uint32_t yellow[SIDE * SIDE], seen[SIDE * SIDE];
    for (int i = 0; i < SIDE * SIDE; i++)
        yellow[i] = 0xff00ffff;
    id<Tex> a = target(70, 5, 1), b = target(70, 5, 1);
    MRegion half = {{0, 0, 0}, {SIDE / 2, SIDE, 1}}, whole = {{0, 0, 0}, {SIDE, SIDE, 1}};
    for (int k = 0; k < 3; k++) {
        id<Cmd> c = [queue commandBuffer];
        [[c renderCommandEncoderWithDescriptor:pass(a, 1, 0, 0, 1)] endEncoding];
        finish(c);
        [a replaceRegion:half
              mipmapLevel:0
                    slice:0
                withBytes:yellow
              bytesPerRow:SIDE * 4
            bytesPerImage:0];
        c = [queue commandBuffer];
        id<Render> e = [c renderCommandEncoderWithDescriptor:pass(b, 0, 0, 0, 1)];
        copy_of(e, a, ALL);
        [e endEncoding];
        finish(c);
        [b getBytes:seen
              bytesPerRow:SIDE * 4
            bytesPerImage:0
               fromRegion:whole
              mipmapLevel:0
                    slice:0];
        OK(seen[5] == 0xff00ffff && seen[SIDE - 2] == 0xff0000ff);
        [a getBytes:seen
              bytesPerRow:SIDE * 4
            bytesPerImage:0
               fromRegion:whole
              mipmapLevel:0
                    slice:0];
        OK(seen[5] == 0xff00ffff && seen[SIDE - 2] == 0xff0000ff);
    }
}

static void depths(void) {
    id<Tex> near_ = target(DEPTH, 5, 1), color = target(FLOATS, 5, 1), copy = target(DEPTH, 5, 1);
    MTLDepthStencilDescriptor *s = [MTLDepthStencilDescriptor new];
    s.depthCompareFunction = 7;
    s.depthWriteEnabled = YES;
    id state = [dev newDepthStencilStateWithDescriptor:s];
    for (int k = 0; k < 3; k++) {
        id<Cmd> c = [queue commandBuffer];
        MTLRenderPassDescriptor *p = [MTLRenderPassDescriptor renderPassDescriptor];
        p.depthAttachment.texture = near_;
        p.depthAttachment.loadAction = 2;
        p.depthAttachment.storeAction = 1;
        p.depthAttachment.clearDepth = 1;
        id<Render> e = [c renderCommandEncoderWithDescriptor:p];
        Uni whole = {{0, 0, 0, 0}, .25, 1};
        [e setRenderPipelineState:stage];
        [e setDepthStencilState:state];
        [e setScissorRect:LEFT];
        [e setVertexBuffer:quad offset:0 atIndex:16];
        [e setVertexBytes:&whole length:sizeof whole atIndex:1];
        [e drawPrimitives:4 vertexStart:0 vertexCount:4];
        [e endEncoding];
        id<Blit> x = [c blitCommandEncoder];
        to_texture(x, near_, copy, (MSize){SIDE, SIDE, 1}, (MOrigin){0, 0, 0});
        [x endEncoding];
        for (int i = 0; i < 2; i++) {
            MTLRenderPipelineDescriptor *d = pdesc(@"fnear", FLOATS);
            static id read;
            if (!read)
                read = pipe_(d);
            id was = show;
            show = read;
            e = [c renderCommandEncoderWithDescriptor:pass(color, 0, 0, 0, 1)];
            copy_of(e, i ? copy : near_, ALL);
            [e endEncoding];
            show = was;
            x = [c blitCommandEncoder];
            to_buffer(x, color, i);
            to_buffer(x, copy, 2);
            [x endEncoding];
        }
        finish(c);
        const float *v = [back contents];
        for (int i = 0; i < 3; i++) {
            const float *row = v + i * SIDE * SIDE;
            OK(row[5] == .25f && row[SIDE - 5] == 1);
        }
    }
}

static void smoothed(void) {
    id<Tex> many = target(70, 4, 4), one = target(70, 5, 1), out = target(70, 5, 1);
    MTLRenderPipelineDescriptor *d = pdesc(@"fconst", 70);
    d.sampleCount = 4;
    id wide = pipe_(d), was = paint;
    for (int k = 0; k < 3; k++) {
        id<Cmd> c = [queue commandBuffer];
        for (int part = 0; part < 2; part++) {
            MTLRenderPassDescriptor *p = pass(many, 1, 0, 0, 1);
            p.colorAttachments[0].loadAction = part ? 1 : 2;
            p.colorAttachments[0].storeAction = part ? 2 : 0;
            p.colorAttachments[0].resolveTexture = part ? one : nil;
            id<Render> e = [c renderCommandEncoderWithDescriptor:p];
            paint = wide;
            quad_with(e, 0, !part, part, part ? RIGHT : LEFT);
            paint = was;
            [e endEncoding];
        }
        id<Render> e = [c renderCommandEncoderWithDescriptor:pass(out, 0, 0, 0, 1)];
        copy_of(e, one, ALL);
        [e endEncoding];
        id<Blit> x = [c blitCommandEncoder];
        to_buffer(x, out, 0);
        [x endEncoding];
        finish(c);
        OK(pixel(0, 5, 5, 0, 255, 0) && pixel(0, 60, 5, 0, 0, 255));
    }
}

int main(void) {
    start();
    quad = [dev newBufferWithBytes:QUAD length:sizeof QUAD options:0];
    back = [dev newBufferWithLength:3 * SIDE * SIDE * 4 options:0];
    paint = pipe_(pdesc(@"fconst", 70));
    show = pipe_(pdesc(@"fnear", 70));
    MTLRenderPipelineDescriptor *d = pdesc(nil, 0);
    d.depthAttachmentPixelFormat = DEPTH;
    stage = pipe_(d);
    static const struct {
        const char *name;
        void (*check)(void);
    } CHECKS[] = {{"drawn on, read, drawn on again", turns},
                  {"copied both ways in one pass", both_ways},
                  {"read while drawn on", read_while_drawn_on},
                  {"written and read by the processor", by_the_processor},
                  {"depth read and copied", depths},
                  {"smoothed edges", smoothed}};
    for (int i = 0; i < 6; i++)
        @autoreleasepool {
            int was = bad;
            CHECKS[i].check();
            printf("%s %s\n", bad == was ? "ok  " : "BAD ", CHECKS[i].name);
        }
    printf("layouts: %d problems\n", bad);
    return bad != 0;
}
