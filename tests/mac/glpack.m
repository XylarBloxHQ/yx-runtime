#include "gl.h"

typedef struct _f FILE;

FILE *fopen(const char *, const char *);
unsigned long fread(void *, unsigned long, unsigned long, FILE *);
int fseek(FILE *, long, int);
long ftell(FILE *);

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc < 2) {
            printf("usage: glpack file [link]\n");
            return 2;
        }
        FILE *f = fopen(argv[1], "rb");
        if (!f) {
            printf("cannot read %s\n", argv[1]);
            return 2;
        }
        fseek(f, 0, 2);
        long n = ftell(f);
        fseek(f, 0, 0);
        unsigned char *d = malloc(n + 1);
        if (fread(d, 1, n, f) != n)
            return 2;
        const unsigned a[] = {84, 1, 73, 5, 8, 24, 11, 8, 13, 8, 99, 0x3200, 0};
        NSOpenGLPixelFormat *fmt = [[NSOpenGLPixelFormat alloc] initWithAttributes:a];
        NSOpenGLContext *c = [[NSOpenGLContext alloc] initWithFormat:fmt shareContext:0];
        [c makeCurrentContext];
        if (load())
            return 1;
        void (*param)(GLuint, GLenum, GLint) = dlsym((void *)-2, "glProgramParameteri");
        printf("%s\n", glGetString(0x1F02));

#define H(o) (*(unsigned short *)(d + (o)))
        int names = H(12), sw = H(8), sw2 = H(10), count = H(14);
        long name = 20 + 64;
        long rec = name + names * 68L + sw * 64L - 0;
        rec = 0x7a7c;
        (void)sw;
        (void)sw2;
        int seen = 0, bad = 0, badlink = 0, warned = 0;
        long last = -1;
        unsigned long long t0 = mach_absolute_time();
        for (int i = 0; i < count; i++) {
            unsigned char *r = d + rec + i * 64L;
            unsigned at = *(unsigned *)(r + 16), size = *(unsigned *)(r + 20);
            char kind = r[28];
            unsigned id = *(unsigned short *)(r + 30);
            if (at <= last || at + size > n)
                continue;
            last = at;
            const char *src = (char *)d + at;
            GLint len = size;
            GLuint s = glCreateShader(kind == 'v' ? 0x8B31 : 0x8B30);
            glShaderSource(s, 1, &src, &len);
            glCompileShader(s);
            GLint ok = 0;
            glGetShaderiv(s, 0x8B81, &ok);
            seen++;
            char log[3000];
            log[0] = 0;
            glGetShaderInfoLog(s, 3000, 0, log);
            const char *nm = (char *)d + name + id * 68L;
            if (!ok) {
                bad++;
                printf("FAIL %s (%c, %u bytes)\n%s\n", nm, kind, size, log);
            } else if (log[0]) {
                if (!warned++)
                    printf("first remark, %s: %s\n", nm, log);
            }
            if (ok && argc > 2) {
                GLuint p = glCreateProgram();
                param(p, 0x8258, 1);
                glAttachShader(p, s);
                glLinkProgram(p);
                glGetProgramiv(p, 0x8B82, &ok);
                if (!ok) {
                    glGetProgramInfoLog(p, 3000, 0, log);
                    badlink++;
                    printf("LINK %s: %s\n", nm, log);
                }

                glDeleteProgram(p);
            }

            glDeleteShader(s);
        }

        printf("%d shaders, %d do not compile, %d with remarks, %d do not link, %.1f s, error %x\n",
               seen, bad, warned, badlink, (mach_absolute_time() - t0) / 1e9, glGetError());
        return bad || badlink;
    }
}
