typedef signed char BOOL_;
typedef unsigned long NSUInteger;

typedef struct {
    double x, y, w, h;
} Rect4;

int printf(const char *, ...);
int strcmp(const char *, const char *);
void *calloc(unsigned long, unsigned long);

typedef struct _pt *pthread_t;

int pthread_create(pthread_t *, const void *, void *(*)(void *), void *);
int pthread_join(pthread_t, void **);
void *_Block_copy(const void *);
void _Block_release(const void *);
extern id objc_getAssociatedObject(id, const void *);
extern void objc_setAssociatedObject(id, const void *, id, unsigned long);
extern Class objc_allocateClassPair(Class, const char *, unsigned long);
extern void objc_registerClassPair(Class);
extern _Bool class_addMethod(Class, SEL, void *, const char *);

@protocol Speaks
- (int)speak:(int)n;
@end

@protocol NSCopying
- (id)copyWithZone:(void *)z;
@end

__attribute__((objc_root_class))
@interface NSObject {
    Class isa;
}
+ (id)alloc;
+ (id)new;
- (id)init;
- (void)dealloc;
+ (Class)class;
- (Class)class;
- (_Bool)respondsToSelector:(SEL)s;
- (_Bool)isKindOfClass:(Class)c;
- (_Bool)conformsToProtocol:(Protocol *)p;
- (id)performSelector:(SEL)s withObject:(id)o;
@end

static int bad, freed, inits, loads;
static _Bool ready;

#define OK(c)                                           \
    do {                                                \
        if (!(c)) {                                     \
            bad++;                                      \
            printf("FAIL line %d: %s\n", __LINE__, #c); \
        }                                               \
    } while (0)

@interface Animal : NSObject <Speaks> {
    int legs;
    double weight;
}
@property(copy) id<NSCopying> tag;
@property(strong) Animal *friend;
@property(weak) Animal *shy;
- (int)legs;
- (Rect4)frame;
@end

@implementation Animal

+ (void)load {
    loads++;
}

+ (void)initialize {
    if (self == [Animal class]) {
        inits++;
        ready = 1;
    }
}

- (id)init {
    if ((self = [super init])) {
        legs = 4;
        weight = 2.5;
    }
    return self;
}

- (int)legs {
    return legs;
}

- (int)speak:(int)n {
    return n + legs;
}

- (Rect4)frame {
    return (Rect4){weight, 2, 3, legs};
}

- (void)dealloc {
    __atomic_fetch_add(&freed, 1, __ATOMIC_RELAXED);
}

@end

struct Guard {
    int *p;
};

@interface Dog : Animal {
    int tricks;
}
- (int)tricks;
@end

@implementation Dog

- (id)init {
    if ((self = [super init]))
        tricks = 7;
    return self;
}

- (int)tricks {
    return tricks;
}

- (int)speak:(int)n {
    return [super speak:n] * 2;
}

- (Rect4)frame {
    Rect4 r = [super frame];
    r.x += 1;
    return r;
}

@end

@interface Animal (More)
- (int)more;
@end

@implementation Animal (More)

+ (void)load {
    loads += 10;
}

- (int)more {
    return 99;
}

@end

static int sum(int n, ...) {
    __builtin_va_list a;
    __builtin_va_start(a, n);
    int s = 0;
    while (n--)
        s += __builtin_va_arg(a, int);
    __builtin_va_end(a);
    return s;
}

static void *work(void *p) {
    for (int i = 0; i < 20000; i++)
        @autoreleasepool {
            Animal *a = i & 1 ? [Dog new] : [Animal new];
            Animal *b = (__bridge Animal *)p;
            a.friend = b;
            __weak Animal *w = b;
            Animal *s = w;
            if ([s legs] != 4 || [a speak:1] != (i & 1 ? 10 : 5))
                return p;
            @synchronized(b) {
                static int n;
                n++;
            }
        }
    return 0;
}

static int nine(id me, SEL s) {
    return 9;
}

static void make_a_class(void) {
    Class made = objc_allocateClassPair([Dog class], "MadeDog", 0);
    objc_registerClassPair(made);
    OK(!objc_allocateClassPair([Dog class], "MadeDog", 0));
    Class child = objc_allocateClassPair(made, "MadePuppy", 0);
    OK(class_addMethod(child, @selector(tricks), (void *)nine, "i@:"));
    OK(!class_addMethod(child, @selector(tricks), (void *)nine, "i@:"));
    objc_registerClassPair(child);

    int was = freed;
    @autoreleasepool {
        Dog *dog = [made new];
        Dog *puppy = [child new];
        OK([dog legs] == 4 && [puppy legs] == 4);
        OK(class_addMethod(made, @selector(legs), (void *)nine, "i@:"));
        OK(!class_addMethod(made, @selector(legs), (void *)nine, "i@:"));
        OK([puppy legs] == 9 && [puppy tricks] == 9);
        dog.friend = [Animal new];
        OK([dog legs] == 9 && [dog tricks] == 7 && [dog isKindOfClass:[Dog class]]);
        OK([[Dog new] legs] == 4);
    }
    OK(freed == was + 4);
}

int main(void) {
    OK(loads == 11);
    OK(inits == 0);
    @autoreleasepool {
        Dog *d = [Dog new];
        OK(inits == 1 && ready);
        OK([d legs] == 4 && [d tricks] == 7);
        OK([d speak:3] == 14);
        OK([d more] == 99);
        Rect4 r = [d frame];
        OK(r.x == 3.5 && r.y == 2 && r.h == 4);
        Dog *none = 0;
        OK([none legs] == 0 && [none speak:5] == 0);
        OK([d isKindOfClass:[Animal class]]);
        OK(![[Animal new] isKindOfClass:[Dog class]]);
        OK([d conformsToProtocol:@protocol(Speaks)]);
        OK([d respondsToSelector:@selector(more)] && ![d respondsToSelector:@selector(nothing)]);
        __block int n = 0;
        __block Animal *held = [Animal new];
        int (^add)(int) = ^(int k) {
            n += k;
            return n + [held legs] + [d tricks];
        };
        OK(add(5) == 16);
        id b2 = [(id)add performSelector:@selector(self) withObject:0];
        OK(b2 != 0);
        OK(add(1) == 17 && n == 6);
        held = 0;
        void (^nested)(void) = ^{
            int (^in)(void) = ^{ return add(1); };
            n += in();
        };
        nested();
        OK(n == 14 - 0 || n > 6);
        __weak Animal *w;
        {
            Animal *a = [Animal new];
            w = a;
            OK(w == a);
            a.friend = [Animal new];
            a.shy = d;
            OK(a.shy == d);
            static char key;
            objc_setAssociatedObject(a, &key, [Dog new], 1);
            OK([(Dog *)objc_getAssociatedObject(a, &key) tricks] == 7);
        }

        OK(w == 0);
        d.tag = 0;
        OK(sum(3, 1, 2, 3) == 6);
    }

    @autoreleasepool {
        enum { N = 40000 };

        __block long shared_n = 0;
        __block Animal *kept = [Animal new];
        void **all = calloc(N, sizeof *all);
        int was = freed;
        for (int i = 0; i < N; i++)
            all[i] = _Block_copy((__bridge void *)^{
                shared_n += i;
                (void)[kept legs];
            });
        for (int i = 0; i < N; i++) {
            ((__bridge void (^)(void))all[i])();
            _Block_release(all[i]);
        }
        OK(shared_n == (long)N * (N - 1) / 2);
        OK(freed == was && [kept legs] == 4);
        void *one = _Block_copy((__bridge void *)^{ shared_n++; });
        for (int i = 0; i < N; i++)
            _Block_copy(one);
        for (int i = 0; i < N; i++)
            _Block_release(one);
        shared_n = 0;
        ((__bridge void (^)(void))one)();
        OK(shared_n == 1);
        kept = 0;
        OK(freed == was + 1);
    }

    make_a_class();

    int before = freed;
    Animal *shared = [Dog new];
    @autoreleasepool {
        pthread_t t[6];
        for (int i = 0; i < 6; i++)
            pthread_create(&t[i], 0, work, (__bridge void *)shared);
        for (int i = 0; i < 6; i++) {
            void *r;
            pthread_join(t[i], &r);
            OK(r == 0);
        }
    }

    OK(freed - before == 120000);
    OK([shared legs] == 4);
    printf(bad ? "objc: %d problems, freed %d\n" : "objc ok, freed %2$d\n", bad, freed);
    return bad ? 1 : 0;
}
