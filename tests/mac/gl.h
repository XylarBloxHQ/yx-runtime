typedef unsigned int GLuint, GLenum;
typedef int GLint;
typedef unsigned char GLubyte;
typedef float GLfloat;
typedef long GLsizeiptr;

int printf(const char *, ...);
int strcmp(const char *, const char *);
unsigned long strlen(const char *);
char *strstr(const char *, const char *);
void *malloc(unsigned long);
void free(void *);
void exit(int);
void *dlopen(const char *, int);
void *dlsym(void *, const char *);
unsigned long long mach_absolute_time(void);

typedef struct _pt *pthread_t;

int pthread_create(pthread_t *, const void *, void *(*)(void *), void *);
int pthread_join(pthread_t, void **);

typedef struct {
    double x, y, w, h;
} Rect4;

__attribute__((objc_root_class))
@interface NSObject {
    Class isa;
}
+ (id)alloc;
+ (id)new;
- (id)init;
- (void)dealloc;
+ (Class)class;
@end

@interface NSOpenGLPixelFormat : NSObject
- (id)initWithAttributes:(const unsigned *)a;
- (void)getValues:(GLint *)v forAttribute:(unsigned)a forVirtualScreen:(GLint)s;
@end

@interface NSOpenGLContext : NSObject
- (id)initWithFormat:(NSOpenGLPixelFormat *)f shareContext:(NSOpenGLContext *)s;
- (void)makeCurrentContext;
- (void)flushBuffer;
- (void)update;
- (void)setView:(id)v;
- (id)view;
- (void)clearDrawable;
+ (NSOpenGLContext *)currentContext;
+ (void)clearCurrentContext;
- (void)setValues:(const GLint *)v forParameter:(long)p;
- (void)getValues:(GLint *)v forParameter:(long)p;
- (void *)CGLContextObj;
@end

void glClearColor(GLfloat, GLfloat, GLfloat, GLfloat);
void glClear(GLuint);
void glViewport(GLint, GLint, GLint, GLint);
void glReadPixels(GLint, GLint, GLint, GLint, GLenum, GLenum, void *);
GLenum glGetError(void);
const GLubyte *glGetString(GLenum);
void glGetIntegerv(GLenum, GLint *);
void glDrawArrays(GLenum, GLint, GLint);
void glGenTextures(GLint, GLuint *);
void glBindTexture(GLenum, GLuint);
void glTexImage2D(GLenum, GLint, GLint, GLint, GLint, GLint, GLenum, GLenum, const void *);
void glTexParameteri(GLenum, GLenum, GLint);
void glEnable(GLenum);
void glScissor(GLint, GLint, GLint, GLint);
void glGetTexImage(GLenum, GLint, GLenum, GLenum, void *);

#define GL2                                                                               \
    X(GLuint, glCreateShader, (GLenum))                                                   \
    X(void, glShaderSource, (GLuint, GLint, const char *const *, const GLint *))          \
    X(void, glCompileShader, (GLuint))                                                    \
    X(void, glGetShaderiv, (GLuint, GLenum, GLint *))                                     \
    X(void, glGetShaderInfoLog, (GLuint, GLint, GLint *, char *))                         \
    X(void, glDeleteShader, (GLuint))                                                     \
    X(GLuint, glCreateProgram, (void))                                                    \
    X(void, glAttachShader, (GLuint, GLuint))                                             \
    X(void, glLinkProgram, (GLuint))                                                      \
    X(void, glGetProgramiv, (GLuint, GLenum, GLint *))                                    \
    X(void, glGetProgramInfoLog, (GLuint, GLint, GLint *, char *))                        \
    X(void, glUseProgram, (GLuint))                                                       \
    X(void, glDeleteProgram, (GLuint))                                                    \
    X(GLint, glGetUniformLocation, (GLuint, const char *))                                \
    X(void, glUniform1i, (GLint, GLint))                                                  \
    X(void, glGenVertexArrays, (GLint, GLuint *))                                         \
    X(void, glBindVertexArray, (GLuint))                                                  \
    X(void, glGenBuffers, (GLint, GLuint *))                                              \
    X(void, glBindBuffer, (GLenum, GLuint))                                               \
    X(void, glBufferData, (GLenum, GLsizeiptr, const void *, GLenum))                     \
    X(void, glVertexAttribPointer, (GLuint, GLint, GLenum, GLubyte, GLint, const void *)) \
    X(void, glEnableVertexAttribArray, (GLuint))                                          \
    X(void, glBindAttribLocation, (GLuint, GLuint, const char *))                         \
    X(void, glGenFramebuffers, (GLint, GLuint *))                                         \
    X(void, glBindFramebuffer, (GLenum, GLuint))                                          \
    X(void, glFramebufferTexture2D, (GLenum, GLenum, GLenum, GLuint, GLint))              \
    X(GLenum, glCheckFramebufferStatus, (GLenum))                                         \
    X(const GLubyte *, glGetStringi, (GLenum, GLuint))                                    \
    X(void *, glFenceSync, (GLenum, GLuint))                                              \
    X(GLenum, glClientWaitSync, (void *, GLuint, unsigned long long))

#define X(r, n, a) static r(*n) a;

GL2
#undef X

static int load(void) {
    void *l = dlopen("/System/Library/Frameworks/OpenGL.framework/Versions/Current/OpenGL", 1);
    int bad = 0;
    if (!l) {
        printf("no OpenGL.framework\n");
        return 1;
    }

#define X(r, n, a)                        \
    if (!(*(void **)&n = dlsym(l, #n))) { \
        printf("no %s\n", #n);            \
        bad++;                            \
    }
    GL2

#undef X
    return bad;
}
