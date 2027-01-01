#include <stdint.h>

typedef unsigned long NSUInteger;
typedef signed char BOOL;
typedef double CGFloat;

typedef struct {
    CGFloat x, y, w, h;
} NSRect;

typedef struct {
    CGFloat w, h;
} NSSize;

typedef struct {
    NSUInteger at, n;
} NSRange;

#define YES 1
#define NO 0
#define nil ((id)0)

int printf(const char *, ...);
int snprintf(char *, unsigned long, const char *, ...);
int memcmp(const void *, const void *, unsigned long);
void *memset(void *, int, unsigned long);
void *memcpy(void *, const void *, unsigned long);
void *malloc(unsigned long);
void free(void *);
char *getenv(const char *);
int usleep(unsigned);
void _exit(int);
void exit(int);
int system(const char *);
int fflush(void *);
int atoi(const char *);

typedef struct _pt *pthread_t;

int pthread_create(pthread_t *, const void *, void *(*)(void *), void *);
int pthread_join(pthread_t, void **);
double CACurrentMediaTime(void);

struct timespec_ {
    long s, ns;
};

int clock_gettime(int, struct timespec_ *);

@class NSString;

__attribute__((objc_root_class))
@interface NSObject {
    Class isa;
}
+ (instancetype)alloc;
+ (instancetype)new;
- (instancetype)init;
@end

@interface NSString : NSObject
+ (NSString *)stringWithUTF8String:(const char *)s;
- (const char *)UTF8String;
@end

@interface NSConstantString : NSString
@end

@interface NSError : NSObject
- (NSString *)localizedDescription;
@end

typedef struct {
    NSUInteger w, h, d;
} MSize;

typedef struct {
    NSUInteger x, y, z;
} MOrigin;

typedef struct {
    MOrigin o;
    MSize s;
} MRegion;

typedef struct {
    double x, y, w, h, n, f;
} MView;

typedef struct {
    NSUInteger x, y, w, h;
} MCut;

typedef struct {
    double r, g, b, a;
} MColor;

@interface MTLTextureDescriptor : NSObject
+ (instancetype)texture2DDescriptorWithPixelFormat:(NSUInteger)f
                                             width:(NSUInteger)w
                                            height:(NSUInteger)h
                                         mipmapped:(BOOL)m;
@property NSUInteger textureType, pixelFormat, width, height, depth, mipmapLevelCount, sampleCount,
    arrayLength, usage, storageMode, resourceOptions;
@end

@interface MTLSamplerDescriptor : NSObject
@property NSUInteger minFilter, magFilter, mipFilter, sAddressMode, tAddressMode, maxAnisotropy;
@end

@interface MTLStencilDescriptor : NSObject
@property NSUInteger stencilCompareFunction, depthStencilPassOperation, stencilFailureOperation,
    depthFailureOperation;
@property uint32_t readMask, writeMask;
@end

@interface MTLDepthStencilDescriptor : NSObject
@property NSUInteger depthCompareFunction;
@property(getter=isDepthWriteEnabled) BOOL depthWriteEnabled;
@property(retain) MTLStencilDescriptor *frontFaceStencil, *backFaceStencil;
@end

@protocol Tex;

@interface Att : NSObject
@property(retain) id<Tex> texture, resolveTexture;
@property NSUInteger level, slice, loadAction, storeAction;
@property MColor clearColor;
@property double clearDepth;
@property uint32_t clearStencil;
@end

@interface Atts : NSObject
- (Att *)objectAtIndexedSubscript:(NSUInteger)i;
@end

@protocol Buf
- (void *)contents;
- (NSUInteger)length;
- (void)didModifyRange:(NSRange)r;
- (NSUInteger)storageMode;
- (id)newTextureWithDescriptor:(id)d offset:(NSUInteger)o bytesPerRow:(NSUInteger)r;
@end

@protocol Tex
- (void)replaceRegion:(MRegion)r
          mipmapLevel:(NSUInteger)l
                slice:(NSUInteger)s
            withBytes:(const void *)p
          bytesPerRow:(NSUInteger)a
        bytesPerImage:(NSUInteger)b;
- (void)getBytes:(void *)p
      bytesPerRow:(NSUInteger)a
    bytesPerImage:(NSUInteger)b
       fromRegion:(MRegion)r
      mipmapLevel:(NSUInteger)l
            slice:(NSUInteger)s;
- (id<Tex>)newTextureViewWithPixelFormat:(NSUInteger)f
                             textureType:(NSUInteger)t
                                  levels:(NSRange)l
                                  slices:(NSRange)s;
- (NSUInteger)width;
- (NSUInteger)height;
@end

@interface MTLRenderPassDescriptor : NSObject
+ (instancetype)renderPassDescriptor;
@property(readonly) Atts *colorAttachments;
@property(retain) Att *depthAttachment, *stencilAttachment;
@property(retain) id<Buf> visibilityResultBuffer;
@end

@interface Blend : NSObject
@property NSUInteger pixelFormat, sourceRGBBlendFactor, destinationRGBBlendFactor,
    rgbBlendOperation, sourceAlphaBlendFactor, destinationAlphaBlendFactor, writeMask;
@property(getter=isBlendingEnabled) BOOL blendingEnabled;
@end

@interface Blends : NSObject
- (Blend *)objectAtIndexedSubscript:(NSUInteger)i;
@end

@interface VAttr : NSObject
@property NSUInteger format, offset, bufferIndex;
@end

@interface VAttrs : NSObject
- (VAttr *)objectAtIndexedSubscript:(NSUInteger)i;
@end

@interface VLay : NSObject
@property NSUInteger stride, stepFunction, stepRate;
@end

@interface VLays : NSObject
- (VLay *)objectAtIndexedSubscript:(NSUInteger)i;
@end

@interface MTLVertexDescriptor : NSObject
@property(readonly) VAttrs *attributes;
@property(readonly) VLays *layouts;
@end

@interface MTLRenderPipelineDescriptor : NSObject
@property(retain) id vertexFunction, fragmentFunction;
@property(copy) MTLVertexDescriptor *vertexDescriptor;
@property NSUInteger sampleCount, depthAttachmentPixelFormat, stencilAttachmentPixelFormat;
@property(readonly) Blends *colorAttachments;
@end

@interface MTLHeapDescriptor : NSObject
@property NSUInteger size, storageMode;
@end

@protocol Enc
- (void)endEncoding;
@end

@protocol Render <Enc>
- (void)setRenderPipelineState:(id)p;
- (void)setDepthStencilState:(id)p;
- (void)setViewport:(MView)v;
- (void)setScissorRect:(MCut)r;
- (void)setCullMode:(NSUInteger)m;
- (void)setFrontFacingWinding:(NSUInteger)m;
- (void)setStencilReferenceValue:(uint32_t)v;
- (void)setVisibilityResultMode:(NSUInteger)m offset:(NSUInteger)o;
- (void)setVertexBuffer:(id<Buf>)b offset:(NSUInteger)o atIndex:(NSUInteger)i;
- (void)setFragmentBuffer:(id<Buf>)b offset:(NSUInteger)o atIndex:(NSUInteger)i;
- (void)setVertexBufferOffset:(NSUInteger)o atIndex:(NSUInteger)i;
- (void)setFragmentBufferOffset:(NSUInteger)o atIndex:(NSUInteger)i;
- (void)setVertexBytes:(const void *)p length:(NSUInteger)n atIndex:(NSUInteger)i;
- (void)setFragmentBytes:(const void *)p length:(NSUInteger)n atIndex:(NSUInteger)i;
- (void)setFragmentTexture:(id<Tex>)t atIndex:(NSUInteger)i;
- (void)setFragmentSamplerState:(id)t atIndex:(NSUInteger)i;
- (void)textureBarrier;
- (void)drawPrimitives:(NSUInteger)p vertexStart:(NSUInteger)v vertexCount:(NSUInteger)n;
- (void)drawPrimitives:(NSUInteger)p
           vertexStart:(NSUInteger)v
           vertexCount:(NSUInteger)n
         instanceCount:(NSUInteger)i
          baseInstance:(NSUInteger)b;
- (void)drawIndexedPrimitives:(NSUInteger)p
                   indexCount:(NSUInteger)n
                    indexType:(NSUInteger)t
                  indexBuffer:(id<Buf>)b
            indexBufferOffset:(NSUInteger)o;
- (void)drawIndexedPrimitives:(NSUInteger)p
                   indexCount:(NSUInteger)n
                    indexType:(NSUInteger)t
                  indexBuffer:(id<Buf>)b
            indexBufferOffset:(NSUInteger)o
                instanceCount:(NSUInteger)i
                   baseVertex:(long)v
                 baseInstance:(NSUInteger)k;
- (void)drawPrimitives:(NSUInteger)p indirectBuffer:(id<Buf>)b indirectBufferOffset:(NSUInteger)o;
- (void)drawIndexedPrimitives:(NSUInteger)p
                    indexType:(NSUInteger)t
                  indexBuffer:(id<Buf>)b
            indexBufferOffset:(NSUInteger)o
               indirectBuffer:(id<Buf>)c
         indirectBufferOffset:(NSUInteger)d;
@end

@protocol Many <Enc>
- (id<Render>)renderCommandEncoder;
@end

@protocol Blit <Enc>
- (void)copyFromBuffer:(id<Buf>)b
           sourceOffset:(NSUInteger)o
      sourceBytesPerRow:(NSUInteger)r
    sourceBytesPerImage:(NSUInteger)m
             sourceSize:(MSize)s
              toTexture:(id<Tex>)t
       destinationSlice:(NSUInteger)l
       destinationLevel:(NSUInteger)v
      destinationOrigin:(MOrigin)d
                options:(NSUInteger)x;
- (void)copyFromTexture:(id<Tex>)t
                 sourceSlice:(NSUInteger)l
                 sourceLevel:(NSUInteger)v
                sourceOrigin:(MOrigin)d
                  sourceSize:(MSize)s
                    toBuffer:(id<Buf>)b
           destinationOffset:(NSUInteger)o
      destinationBytesPerRow:(NSUInteger)r
    destinationBytesPerImage:(NSUInteger)m
                     options:(NSUInteger)x;
- (void)synchronizeResource:(id)r;
- (void)copyFromBuffer:(id<Buf>)a
          sourceOffset:(NSUInteger)o
              toBuffer:(id<Buf>)b
     destinationOffset:(NSUInteger)p
                  size:(NSUInteger)n;
- (void)copyFromTexture:(id<Tex>)a
            sourceSlice:(NSUInteger)l
            sourceLevel:(NSUInteger)v
           sourceOrigin:(MOrigin)o
             sourceSize:(MSize)s
              toTexture:(id<Tex>)b
       destinationSlice:(NSUInteger)l2
       destinationLevel:(NSUInteger)v2
      destinationOrigin:(MOrigin)o2;
- (void)fillBuffer:(id<Buf>)b range:(NSRange)r value:(uint8_t)v;
- (void)generateMipmapsForTexture:(id<Tex>)t;
- (void)synchronizeResource:(id)r;
@end

@protocol Comp <Enc>
- (void)setComputePipelineState:(id)p;
- (void)setBuffer:(id<Buf>)b offset:(NSUInteger)o atIndex:(NSUInteger)i;
- (void)setBytes:(const void *)p length:(NSUInteger)n atIndex:(NSUInteger)i;
- (void)setTexture:(id<Tex>)t atIndex:(NSUInteger)i;
- (void)setSamplerState:(id)s atIndex:(NSUInteger)i;
- (void)dispatchThreadgroups:(MSize)g threadsPerThreadgroup:(MSize)t;
@end

@protocol Draw
- (id<Tex>)texture;
- (void)present;
- (void)addPresentedHandler:(void (^)(id<Draw>))b;
- (double)presentedTime;
@end

@protocol Cmd
- (id<Render>)renderCommandEncoderWithDescriptor:(MTLRenderPassDescriptor *)d;
- (id<Many>)parallelRenderCommandEncoderWithDescriptor:(MTLRenderPassDescriptor *)d;
- (id<Blit>)blitCommandEncoder;
- (id<Comp>)computeCommandEncoder;
- (void)commit;
- (void)enqueue;
- (void)waitUntilCompleted;
- (void)waitUntilScheduled;
- (void)addCompletedHandler:(void (^)(id<Cmd>))b;
- (void)presentDrawable:(id<Draw>)d;
- (NSUInteger)status;
- (void)encodeSignalEvent:(id)e value:(uint64_t)v;
- (void)encodeWaitForEvent:(id)e value:(uint64_t)v;
@end

@protocol Queue
- (id<Cmd>)commandBuffer;
- (id<Cmd>)commandBufferWithUnretainedReferences;
@end

@interface NSString (Text)
+ (instancetype)stringWithContentsOfFile:(NSString *)f encoding:(NSUInteger)c error:(NSError **)e;
- (BOOL)containsString:(NSString *)s;
@end

@interface NSArray : NSObject
- (NSUInteger)count;
- (id)objectAtIndexedSubscript:(NSUInteger)i;
@end

float fabsf(float);
float fmaxf(float, float);
float fminf(float, float);
float sqrtf(float);
float floorf(float);

@protocol Lib
- (id)newFunctionWithName:(NSString *)n;
- (NSArray *)functionNames;
@end

@protocol Event
- (uint64_t)signaledValue;
- (void)setSignaledValue:(uint64_t)v;
@end

@protocol Heap
- (id<Buf>)newBufferWithLength:(NSUInteger)n options:(NSUInteger)o;
- (id<Tex>)newTextureWithDescriptor:(MTLTextureDescriptor *)d;
- (NSUInteger)usedSize;
@end

@protocol Dev
- (NSString *)name;
- (id<Queue>)newCommandQueue;
- (id<Buf>)newBufferWithLength:(NSUInteger)n options:(NSUInteger)o;
- (id<Buf>)newBufferWithBytes:(const void *)p length:(NSUInteger)n options:(NSUInteger)o;
- (id<Tex>)newTextureWithDescriptor:(MTLTextureDescriptor *)d;
- (id)newSamplerStateWithDescriptor:(MTLSamplerDescriptor *)d;
- (id)newDepthStencilStateWithDescriptor:(MTLDepthStencilDescriptor *)d;
- (id<Lib>)newLibraryWithFile:(NSString *)f error:(NSError **)e;
- (id<Lib>)newLibraryWithSource:(NSString *)t options:(id)o error:(NSError **)e;
- (void)newLibraryWithSource:(NSString *)t
                     options:(id)o
           completionHandler:(void (^)(id<Lib>, NSError *))b;
- (id)newRenderPipelineStateWithDescriptor:(MTLRenderPipelineDescriptor *)d error:(NSError **)e;
- (id)newComputePipelineStateWithFunction:(id)f error:(NSError **)e;
- (id<Event>)newSharedEvent;
- (id<Heap>)newHeapWithDescriptor:(MTLHeapDescriptor *)d;
- (NSUInteger)recommendedMaxWorkingSetSize;
- (NSUInteger)currentAllocatedSize;
- (BOOL)supportsFamily:(long)f;
- (BOOL)supportsTextureSampleCount:(NSUInteger)n;
- (BOOL)hasUnifiedMemory;
- (BOOL)isDepth24Stencil8PixelFormatSupported;
@end

extern id<Dev> MTLCreateSystemDefaultDevice(void) __attribute__((ns_returns_retained));

static int bad;
static id<Dev> dev;
static id<Queue> queue;
static id<Lib> lib;

#define OK(c)                                           \
    do {                                                \
        if (!(c)) {                                     \
            bad++;                                      \
            printf("FAIL line %d: %s\n", __LINE__, #c); \
        }                                               \
    } while (0)

static MTLRenderPipelineDescriptor *pdesc(NSString *f, NSUInteger format) {
    MTLRenderPipelineDescriptor *d = [MTLRenderPipelineDescriptor new];
    d.vertexFunction = [lib newFunctionWithName:@"vmain"];
    d.fragmentFunction = f ? [lib newFunctionWithName:f] : nil;
    d.colorAttachments[0].pixelFormat = format;
    MTLVertexDescriptor *v = [MTLVertexDescriptor new];
    v.attributes[0].format = 29;
    v.attributes[0].bufferIndex = 16;
    v.attributes[1].format = 9;
    v.attributes[1].offset = 8;
    v.attributes[1].bufferIndex = 16;
    v.layouts[16].stride = 12;
    d.vertexDescriptor = v;
    return d;
}

static id pipe_(MTLRenderPipelineDescriptor *d) {
    NSError *e = nil;
    id p = [dev newRenderPipelineStateWithDescriptor:d error:&e];
    if (!p) {
        printf("pipeline: %s\n", [[e localizedDescription] UTF8String]);
        bad++;
    }
    return p;
}

typedef struct {
    float x, y;
    uint8_t c[4];
} Vtx;

typedef struct {
    float move[4], z, scale;
} Uni;

static id<Tex> texture(NSUInteger f, NSUInteger w, NSUInteger h, NSUInteger usage,
                       NSUInteger storage, BOOL mips) {
    MTLTextureDescriptor *d = [MTLTextureDescriptor texture2DDescriptorWithPixelFormat:f
                                                                                 width:w
                                                                                height:h
                                                                             mipmapped:mips];
    d.usage = usage;
    d.storageMode = storage;
    return [dev newTextureWithDescriptor:d];
}

static MTLRenderPassDescriptor *pass(id<Tex> t, float r, float g, float b, float a) {
    MTLRenderPassDescriptor *p = [MTLRenderPassDescriptor renderPassDescriptor];
    p.colorAttachments[0].texture = t;
    p.colorAttachments[0].loadAction = 2;
    p.colorAttachments[0].storeAction = 1;
    p.colorAttachments[0].clearColor = (MColor){r, g, b, a};
    return p;
}

static void start(void) {
    dev = MTLCreateSystemDefaultDevice();
    if (!dev) {
        printf("no device\n");
        exit(2);
    }
    queue = [dev newCommandQueue];
    NSError *e = nil;
    lib = [dev newLibraryWithFile:[NSString stringWithUTF8String:getenv("METAL_LIB")] error:&e];
    if (!lib) {
        printf("no library\n");
        exit(2);
    }
}
