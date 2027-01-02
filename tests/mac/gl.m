#include "gl.h"

static int bad;
static NSOpenGLPixelFormat *fmt;
static __weak NSOpenGLContext *leftCurrent;

int CGLSetCurrentContext(void *);
void *CGLGetCurrentContext(void);
int CGLGetParameter(void *, int, int *);

@interface NSOpenGLContext (Wrapping)
- (instancetype)initWithCGLContextObj:(void *)context;
@end

#define OK(c)                                           \
    do {                                                \
        if (!(c)) {                                     \
            bad++;                                      \
            printf("FAIL line %d: %s\n", __LINE__, #c); \
        }                                               \
    } while (0)

@interface View : NSObject {
@public
    double w, h;
}
@end

@implementation View

- (Rect4)bounds {
    return (Rect4){0, 0, w, h};
}

@end

static GLuint shader(GLenum k, const char *s) {
    GLuint n = glCreateShader(k);
    glShaderSource(n, 1, &s, 0);
    glCompileShader(n);
    GLint ok;
    glGetShaderiv(n, 0x8B81, &ok);
    if (!ok) {
        char b[2000];
        glGetShaderInfoLog(n, 2000, 0, b);
        printf("%s\n", b);
        bad++;
    }

    return n;
}

static GLuint program(const char *v, const char *f) {
    GLuint p = glCreateProgram();
    glAttachShader(p, shader(0x8B31, v));
    glAttachShader(p, shader(0x8B30, f));
    glBindAttribLocation(p, 0, "at");
    glLinkProgram(p);
    GLint ok;
    glGetProgramiv(p, 0x8B82, &ok);
    OK(ok);
    return p;
}

static unsigned pixel(int x, int y) {
    unsigned p = 0;
    glReadPixels(x, y, 1, 1, 0x1908, 0x1401, &p);
    return p;
}

static void buffer(const float *f, int n) {
    GLuint a, b;
    glGenVertexArrays(1, &a);
    glBindVertexArray(a);
    glGenBuffers(1, &b);
    glBindBuffer(0x8892, b);
    glBufferData(0x8892, n * 4, f, 0x88E4);
    glVertexAttribPointer(0, 2, 0x1406, 0, 8, 0);
    glEnableVertexAttribArray(0);
}

static const char *VS =
    "#version 150\n"
    "in vec2 at; out vec2 uv; void main() { gl_Position = vec4(at, 0, 1); uv = at * 0.5 + 0.5; }";

struct Job {
    NSOpenGLContext *share;
    int n;
};

@interface WorkerContext : NSOpenGLContext
@end

@implementation WorkerContext

- (void)dealloc {
    OK([NSOpenGLContext currentContext] == 0);
    [NSOpenGLContext clearCurrentContext];
}

@end

static void *work(void *p) {
    @autoreleasepool {
        int n = *(int *)p;
        NSOpenGLContext *c = [[WorkerContext alloc] initWithFormat:fmt shareContext:0];
        [c makeCurrentContext];
        if ([NSOpenGLContext currentContext] != c)
            return p;
        GLuint t, f;
        glGenTextures(1, &t);
        glBindTexture(0x0DE1, t);
        glTexImage2D(0x0DE1, 0, 0x8058, 64, 64, 0, 0x1908, 0x1401, 0);
        glGenFramebuffers(1, &f);
        glBindFramebuffer(0x8D40, f);
        glFramebufferTexture2D(0x8D40, 0x8CE0, 0x0DE1, t, 0);
        for (int i = 0; i < 200; i++) {
            glClearColor(n / 255.f, i / 255.f, 0, 1);
            glClear(0x4000);
            if (pixel(5, 5) != (0xff000000u | i << 8 | n))
                return p;
        }

        if (n == 1)
            leftCurrent = c;
        else
            [NSOpenGLContext clearCurrentContext];
        return 0;
    }
}

int main(void) {
    @autoreleasepool {
        const unsigned a[] = {84, 1, 73, 5, 8, 24, 11, 8, 13, 8, 99, 0x3200, 0},
                       a41[] = {5, 99, 0x4100, 0}, a21[] = {5, 0}, none[] = {99, 0x9900, 0};
        fmt = [[NSOpenGLPixelFormat alloc] initWithAttributes:a];
        OK(fmt);
        OK(![[NSOpenGLPixelFormat alloc] initWithAttributes:none]);
        GLint v = 0;
        [fmt getValues:&v forAttribute:13 forVirtualScreen:0];
        OK(v == 8);
        [fmt getValues:&v forAttribute:99 forVirtualScreen:0];
        OK(v == 0x3200);
        if (load())
            return 1;
        NSOpenGLContext *c = [[NSOpenGLContext alloc] initWithFormat:fmt shareContext:0];
        OK(c);
        View *view = [View new];
        view->w = 320;
        view->h = 200;
        [c setView:view];
        [c makeCurrentContext];
        void *raw = [c CGLContextObj];
        for (int i = 0; i < 8; i++)
            [c makeCurrentContext];
        OK(CGLGetCurrentContext() == raw && [NSOpenGLContext currentContext] == c);
        OK(CGLGetParameter(raw, 314, &v) == 0 && v == 1);
        OK(CGLGetParameter(0, 314, &v) == 10004);
        @autoreleasepool {
            NSOpenGLContext *other = [[NSOpenGLContext alloc] initWithCGLContextObj:raw];
            [other makeCurrentContext];
            OK([NSOpenGLContext currentContext] == other);
            OK(CGLSetCurrentContext(raw) == 0);
            OK(CGLGetCurrentContext() == raw && ![NSOpenGLContext currentContext]);
        }
        [c makeCurrentContext];
        OK([NSOpenGLContext currentContext] == c);
        OK([c view] == view);
        GLint one = 1, zero = 0;
        [c setValues:&zero forParameter:222];
        [c getValues:&v forParameter:222];
        OK(v == 0);
        GLint n;
        glGetIntegerv(0x821D, &n);
        GLint prof, flags, vp[4];
        glGetIntegerv(0x9126, &prof);
        glGetIntegerv(0x821E, &flags);
        glGetIntegerv(0x0BA2, vp);
        printf("version %s | shading %s | %s | profile %d flags %d | %d extensions | view %dx%d\n",
               glGetString(0x1F02), glGetString(0x8B8C), glGetString(0x1F01), prof, flags, n, vp[2],
               vp[3]);
        OK(vp[2] == 320 && vp[3] == 200);
        OK(prof == 1);
        OK(glGetError() == 0);
        OK(glGetString(0x1F03) == 0);
        OK(glGetError() == 0x500);
        GLuint t;
        glGenTextures(1, &t);
        unsigned long long t0 = mach_absolute_time();
        for (int i = 0; i < 10000000; i++)
            glBindTexture(0x0DE1, t);
        printf("glBindTexture: %.2f ns a call\n", (mach_absolute_time() - t0) / 1e7);

        glClearColor(0, 0, 1, 1);
        glClear(0x4000);
        GLuint p = program(VS, "#version 150\n"
                               "out vec4 c; void main() { c = vec4(1, 0.5, 0, 1); }");
        buffer((float[]){-0.9, -0.9, 0.9, -0.9, 0, 0.9}, 6);
        glUseProgram(p);
        glDrawArrays(4, 0, 3);
        unsigned m = pixel(160, 80);
        OK(m == 0xff0080ff || m == 0xff007fff);
        OK(pixel(2, 197) == 0xffff0000 && pixel(317, 197) == 0xffff0000);
        printf("triangle: middle %08x corner %08x\n", m, pixel(2, 197));

        unsigned px[] = {0xff0000ff, 0xff00ff00, 0xffff0000, 0xffffffff};
        glBindTexture(0x0DE1, t);
        glTexImage2D(0x0DE1, 0, 0x8058, 2, 2, 0, 0x1908, 0x1401, px);
        glTexParameteri(0x0DE1, 0x2801, 0x2600);
        glTexParameteri(0x0DE1, 0x2800, 0x2600);
        GLuint q = program(
            VS,
            "#version 150\n"
            "uniform sampler2D pic; in vec2 uv; out vec4 c; void main() { c = texture(pic, uv); }");
        glUseProgram(q);
        glUniform1i(glGetUniformLocation(q, "pic"), 0);
        buffer((float[]){-1, -1, 1, -1, -1, 1, 1, 1}, 8);
        glDrawArrays(5, 0, 4);
        unsigned g[] = {pixel(40, 40), pixel(280, 40), pixel(40, 160), pixel(280, 160)};
        for (int i = 0; i < 4; i++)
            OK(g[i] == px[i]);
        printf("quad: %08x %08x %08x %08x\n", g[0], g[1], g[2], g[3]);
        OK(glGetError() == 0);
        [c flushBuffer];

        view->w = 500;
        view->h = 400;
        [c update];
        glViewport(0, 0, 500, 400);
        glClearColor(1, 1, 0, 1);
        glClear(0x4000);
        OK(pixel(499, 399) == 0xff00ffff);

        NSOpenGLContext *d = [[NSOpenGLContext alloc] initWithFormat:fmt shareContext:c];
        OK(d);
        [d makeCurrentContext];
        unsigned back[4] = {0};
        glBindTexture(0x0DE1, t);
        glGetTexImage(0x0DE1, 0, 0x1908, 0x1401, back);
        OK(back[2] == px[2]);
        OK(glCheckFramebufferStatus(0x8D40) == 0x8219);

        View *late = [View new];
        late->w = late->h = 64;
        [d setView:late];
        glClearColor(0, 1, 0, 1);
        glClear(0x4000);
        OK(pixel(63, 63) == 0xff00ff00);
        __weak View *detached = late;
        for (int i = 0; i < 16; i++)
            [d update];
        [d clearDrawable];
        late = 0;
        OK(detached == 0);
        OK([d view] == 0);
        [NSOpenGLContext clearCurrentContext];
        OK([NSOpenGLContext currentContext] == 0);
        for (int k = 0; k < 2; k++) {
            NSOpenGLPixelFormat *f = [[NSOpenGLPixelFormat alloc] initWithAttributes:k ? a21 : a41];
            NSOpenGLContext *x = [[NSOpenGLContext alloc] initWithFormat:f shareContext:0];
            OK(x);
            [x makeCurrentContext];
            printf("%s context: %s\n", k ? "old" : "4.1", glGetString(0x1F02));
            [NSOpenGLContext clearCurrentContext];
        }

        pthread_t th[4];
        int id[4];
        for (int i = 0; i < 4; i++) {
            id[i] = i + 1;
            pthread_create(&th[i], 0, work, &id[i]);
        }
        for (int i = 0; i < 4; i++) {
            void *r;
            pthread_join(th[i], &r);
            OK(r == 0);
        }

        OK(leftCurrent == 0);
        __weak NSOpenGLContext *w = c;
        [NSOpenGLContext clearCurrentContext];
        c = 0;
        (void)w;
        (void)one;
        printf(bad ? "gl: %d problems\n" : "gl ok\n", bad);
        return bad != 0;
    }
}
