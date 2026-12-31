#include <cstdio>
#include <stdexcept>
#include <exception>

#define nil nullptr

#include <typeinfo>
#include <cstdlib>

extern "C" {

Class objc_getClass(const char *);
id objc_exception_throw(id);
void *objc_begin_catch(void *);
void objc_end_catch(void);

typedef void (*Handler)(id, void *);

void objc_setUncaughtExceptionHandler(void (*)(id));
}

@interface NSObject {
    Class isa;
}
+ (id)new;
- (id)self;
+ (id)alloc;
- (id)init;
- (void)dealloc;
- (id)retain;
- (void)release;
- (id)autorelease;
- (unsigned long)retainCount;
@end

@interface NSString : NSObject
- (const char *)UTF8String;
@end

@interface NSException : NSObject
+ (NSException *)exceptionWithName:(NSString *)n reason:(NSString *)r userInfo:(id)u;
- (NSString *)name;
- (NSString *)reason;
- (void)raise;
@end

#define P(...) (printf(__VA_ARGS__), puts(""), fflush(stdout))

static int bad;

static void is(bool ok, const char *what) {
    P("%s %s", ok ? "ok" : "FAILED", what);
    if (!ok)
        bad++;
}

static int gone;

@interface Fault : NSObject {
@public
    int code;
}
@end

@implementation Fault

- (void)dealloc {
    gone++;
    [super dealloc];
}

@end

@interface Worse : Fault
@end

@implementation Worse
@end

@interface Else : NSObject
@end

@implementation Else
@end

struct D {
    int *n;

    D(int *n) : n(n) {}

    ~D() {
        ++*n;
    }
};

__attribute__((noinline)) static void go(int what, int *left) {
    D d(left);
    switch (what) {
    case 0: {
        Fault *f = [Fault new];
        f->code = 5;
        @throw [f autorelease];
    }
    case 1:
        @throw [[Worse new] autorelease];
    case 2:
        throw std::runtime_error("cpp");
    case 3:
        throw 42;
    case 4:
        [[(id)objc_getClass("NSException") exceptionWithName:@"Name" reason:@"Why"
                                                    userInfo:nil] raise];
    case 5:
        @throw [[Else new] autorelease];
    case 6:
        @throw (id)nil;
    }
}

@interface Caller : NSObject
- (void)call:(int)w left:(int *)l;
@end

@implementation Caller

- (void)call:(int)w left:(int *)l {
    @try {
        go(w, l);
    } @finally {
        ++*l;
    }
}

@end

int main(int argc, char **argv) {
    Caller *c = [Caller new];
    if (argc > 1) {
        int l = 0;
        if (argv[1][0] == 'e') {
            @try {
                go(4, &l);
            } @catch (NSException *e) {
                P("NSException %s %s", [[e name] UTF8String], [[e reason] UTF8String]);
                return 0;
            }
        }

        if (argv[1][0] == 'h')
            objc_setUncaughtExceptionHandler([](id e) {
                P("handler %s", [[(NSException *)e reason] UTF8String]);
                fflush(stdout);
            });
        [c call:argv[1][0] == 'o' ? 0 : 4 left:&l];
    }

    int l = 0;
    @try {
        [c call:0 left:&l];
    } @catch (Else *e) {
        is(false, "wrong class");
    } @catch (Fault *f) {
        is(f->code == 5 && l == 2, "object, destructor and @finally");
    }
    l = 0;
    @try {
        go(1, &l);
    } @catch (Fault *f) {
        is(f && l == 1, "subclass");
    }
    @try {
        go(1, &l);
    } @catch (Worse *f) {
        is(f != nil, "exact class");
    }
    try {
        [c call:2 left:&l];
        is(false, "not thrown");
    } catch (std::exception &e) {
        P("C++ through Objective-C: %s", e.what());
    }
    @try {
        go(3, &l);
    } @catch (id e) {
        is(false, "int is not an object");
    } @catch (...) {
        is(true, "C++ caught by @catch (...)");
    }
    try {
        go(0, &l);
    } catch (Fault *f) {
        is(f->code == 5, "object caught by catch (Fault *)");
    }
    try {
        go(1, &l);
    } catch (id e) {
        is(e != nil, "object caught by catch (id)");
    }
    try {
        go(5, &l);
    } catch (Fault *) {
        is(false, "other class");
    } catch (...) {
        is(true, "object caught by catch (...)");
    }
    @try {
        @try {
            go(0, &l);
        } @catch (Fault *f) {
            f->code = 6;
            @throw;
        }
    } @catch (Fault *f) {
        is(f->code == 6, "@throw again");
    }
    @try {
        go(6, &l);
    } @catch (...) {
        is(true, "nil");
    }
    @try {
        @try {
            go(3, &l);
        } @catch (Fault *f) {
            is(false, "int as Fault");
        }
    } @catch (...) {
        is(true, "passed on");
    }
    @try {
        @throw c;
    } @catch (Fault *f) {
    } @catch (id e) {
        is(e == c, "same object");
    }
    int before = gone;
    @autoreleasepool {
        for (int i = 0; i < 100; i++)
            @try {
                @throw [[Fault new] autorelease];
            } @catch (id e) {}
    }

    is(gone == before + 100, "exception objects are freed");
    try {
        throw c;
    } catch (Caller *x) {
        is(x == c, "throw of an object by C++");
    }
    try {
        try {
            go(0, &l);
        } catch (...) {
            throw;
        }
    } catch (Fault *f) {
        is(true, "C++ passes an object on");
    }
    std::exception_ptr p;
    try {
        go(2, &l);
    } catch (...) {
        p = std::current_exception();
    }
    @try {
        std::rethrow_exception(p);
    } @catch (id e) {
        is(false, "C++ as id");
    } @catch (...) {
        is(true, "exception_ptr into @catch (...)");
    }
    P(bad ? "mixed FAILED" : "mixed ok");
    return bad;
}
