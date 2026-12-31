#include "metal.h"

#define DEPTH 252
#define SHADOWS 2048
#define SCENE_DRAWS 400
#define FLIGHT 3

static int width = 1920, height = 1080, samples = 1, wanted = 600;
static NSUInteger format = 115;

static id scene, ground, shade, blur, compose, button, smooth, near_, all, behind;
static id<Tex> shadow, picture, depth, resolved, half, quarter, screen, wood, bumps;
static id<Buf> quad;

static int setting(const char *name, int otherwise) {
    char *text = getenv(name);
    return text ? atoi(text) : otherwise;
}

static id<Tex> target(NSUInteger pixels, int w, int h, int count, NSUInteger usage) {
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:pixels
                                                                                 width:w
                                                                                height:h
                                                                             mipmapped:NO];
    d.usage = usage;
    d.storageMode = 2;
    d.sampleCount = count;
    d.textureType = count > 1 ? 4 : 2;
    return [dev newTextureWithDescriptor:d];
}

static id<Tex> noise(int size) {
    static uint32_t dots[256 * 256];
    unsigned seed = 1;
    for (int i = 0; i < size * size; i++)
        dots[i] = (seed = seed * 1103515245 + 12345) >> 8 | 0xff000000;
    id<Tex> made = texture(70, size, size, 1, 1, NO);
    [made replaceRegion:(MRegion) { {0, 0, 0}, {size, size, 1} }
            mipmapLevel:0
                  slice:0
              withBytes:dots
            bytesPerRow:size * 4
          bytesPerImage:size * size * 4];
    return made;
}

static id depth_state(NSUInteger compare, BOOL write) {
    MTLDepthStencilDescriptor *d = [MTLDepthStencilDescriptor new];
    d.depthCompareFunction = compare;
    d.depthWriteEnabled = write;
    return [dev newDepthStencilStateWithDescriptor:d];
}

static id drawing(NSString *shader, NSUInteger pixels, int count, BOOL deep, BOOL blended) {
    MTLRenderPipelineDescriptor *d = pdesc(shader, pixels);
    d.sampleCount = count;
    d.depthAttachmentPixelFormat = deep ? DEPTH : 0;
    d.colorAttachments[0].blendingEnabled = blended;
    d.colorAttachments[0].sourceRGBBlendFactor = 4;
    d.colorAttachments[0].destinationRGBBlendFactor = 5;
    return pipe_(d);
}

static void piece(id<Render> e, float x, float y, float z, float scale) {
    Uni u = {{x, y, 0, 0}, z, scale};
    [e setVertexBytes:&u length:sizeof u atIndex:1];
    [e drawPrimitives:4 vertexStart:0 vertexCount:4];
}

static void cover(id<Cmd> c, id<Tex> to, id pipeline, id<Tex> from) {
    MTLRenderPassDescriptor *p = pass(to, 0, 0, 0, 1);
    p.colorAttachments[0].loadAction = 0;
    id<Render> e = [c renderCommandEncoderWithDescriptor:p];
    [e setRenderPipelineState:pipeline];
    [e setVertexBuffer:quad offset:0 atIndex:16];
    [e setFragmentTexture:from atIndex:0];
    [e setFragmentSamplerState:smooth atIndex:0];
    piece(e, 0, 0, 0, 1);
    [e endEncoding];
}

static void draw_shadows(id<Cmd> c) {
    MTLRenderPassDescriptor *p = [MTLRenderPassDescriptor renderPassDescriptor];
    p.depthAttachment.texture = shadow;
    p.depthAttachment.loadAction = 2;
    p.depthAttachment.storeAction = 1;
    p.depthAttachment.clearDepth = 1;
    id<Render> e = [c renderCommandEncoderWithDescriptor:p];
    [e setRenderPipelineState:shade];
    [e setDepthStencilState:near_];
    [e setVertexBuffer:quad offset:0 atIndex:16];
    for (int i = 0; i < 100; i++)
        piece(e, i % 10 / 5.f - .9f, i / 10 / 5.f - .9f, .9f - i * .005f, .15f);
    [e endEncoding];
}

static void draw_scene(id<Cmd> c) {
    MTLRenderPassDescriptor *p = pass(picture, .3, .5, .8, 1);
    if (samples > 1) {
        p.colorAttachments[0].resolveTexture = resolved;
        p.colorAttachments[0].storeAction = 2;
    }
    p.depthAttachment.texture = depth;
    p.depthAttachment.loadAction = 2;
    p.depthAttachment.storeAction = setting("KEEP_DEPTH", 0);
    p.depthAttachment.clearDepth = 1;
    id<Render> e = [c renderCommandEncoderWithDescriptor:p];
    [e setRenderPipelineState:scene];
    [e setDepthStencilState:near_];
    [e setVertexBuffer:quad offset:0 atIndex:16];
    [e setFragmentSamplerState:smooth atIndex:0];
    [e setFragmentTexture:wood atIndex:0];
    [e setFragmentTexture:bumps atIndex:1];
    [e setFragmentTexture:shadow atIndex:2];
    float k[4] = {.1f, .1f, .1f, 1};
    [e setFragmentBytes:k length:16 atIndex:0];
    for (int i = 0; i < SCENE_DRAWS; i++)
        piece(e, i * 7 % 20 / 10.f - .95f, i * 3 % 13 / 6.5f - .9f, (i * 37 % 400) / 420.f, .12f);
    piece(e, 0, 0, .98f, 1);
    [e setRenderPipelineState:ground];
    [e setDepthStencilState:behind];
    k[3] = .4f;
    [e setFragmentBytes:k length:16 atIndex:0];
    for (int i = 0; i < 12; i++)
        piece(e, i % 4 / 2.f - .75f, i / 4 / 1.5f - .7f, .2f, .3f);
    [e endEncoding];
}

static void draw_buttons(id<Cmd> c) {
    MTLRenderPassDescriptor *p = pass(screen, 0, 0, 0, 1);
    p.colorAttachments[0].loadAction = 1;
    id<Render> e = [c renderCommandEncoderWithDescriptor:p];
    [e setRenderPipelineState:button];
    [e setVertexBuffer:quad offset:0 atIndex:16];
    for (int i = 0; i < 60; i++)
        piece(e, i % 20 / 10.f - .95f, i / 20 / 10.f - .9f, 0, .04f);
    [e endEncoding];
}

static id<Cmd> frame(void) {
    id<Cmd> c = [queue commandBuffer];
    draw_shadows(c);
    draw_scene(c);
    id<Tex> scene_picture = samples > 1 ? resolved : picture;
    cover(c, half, blur, scene_picture);
    cover(c, quarter, blur, half);
    cover(c, half, blur, quarter);
    cover(c, screen, compose, scene_picture);
    draw_buttons(c);
    [c commit];
    return c;
}

int main(void) {
    @autoreleasepool {
        start();
        width = setting("WIDTH", width);
        height = setting("HEIGHT", height);
        samples = setting("SAMPLES", samples);
        format = setting("PIXELS", format);
        wanted = setting("FRAMES", wanted);

        const Vtx corners[] = {{-1, 1, {255, 220, 200, 255}},
                               {-1, -1, {200, 255, 220, 255}},
                               {1, 1, {220, 200, 255, 255}},
                               {1, -1, {255, 255, 255, 255}}};
        quad = [dev newBufferWithBytes:corners length:sizeof corners options:0];
        wood = noise(256);
        bumps = noise(256);
        shadow = target(DEPTH, SHADOWS, SHADOWS, 1, 5);
        picture = target(format, width, height, samples, samples > 1 ? 4 : 5);
        depth = target(DEPTH, width, height, samples, setting("READ_DEPTH", 0) ? 5 : 4);
        resolved = target(format, width, height, 1, 5);
        half = target(format, width / 2, height / 2, 1, 5);
        quarter = target(format, width / 4, height / 4, 1, 5);
        screen = target(80, width, height, 1, 5);

        shade = drawing(nil, 0, 1, YES, NO);
        scene = drawing(@"fscene", format, samples, YES, NO);
        ground = drawing(@"fscene", format, samples, YES, YES);
        blur = drawing(@"fblur", format, 1, NO, NO);
        compose = drawing(@"flinear", 80, 1, NO, NO);
        button = drawing(@"fcolor", 80, 1, NO, YES);
        near_ = depth_state(1, YES);
        behind = depth_state(1, NO);
        MTLSamplerDescriptor *s = [MTLSamplerDescriptor new];
        s.minFilter = s.magFilter = 1;
        s.sAddressMode = s.tAddressMode = 2;
        smooth = [dev newSamplerStateWithDescriptor:s];

        id<Cmd> flying[FLIGHT] = {nil, nil, nil};
        double begun = 0;
        int warm = wanted / 4;
        for (int i = 0; i < wanted + warm; i++)
            @autoreleasepool {
                [flying[i % FLIGHT] waitUntilCompleted];
                if (i == warm)
                    begun = CACurrentMediaTime();
                flying[i % FLIGHT] = frame();
            }
        for (int i = 0; i < FLIGHT; i++)
            [flying[i] waitUntilCompleted];
        double time = CACurrentMediaTime() - begun;
        printf("%dx%d, %d samples, format %d: %.3f ms a picture\n", width, height, samples,
               (int)format, time / wanted * 1e3);

        static uint32_t dots[64];
        [screen getBytes:dots
              bytesPerRow:256
            bytesPerImage:0
               fromRegion:(MRegion) { {width / 2, height / 2, 0}, {64, 1, 1} }
              mipmapLevel:0
                    slice:0];
        uint32_t sum = 0;
        for (int i = 0; i < 64; i++)
            sum = sum * 31 + dots[i];
        printf("fingerprint %08x\n", sum);
    }
    return bad;
}
