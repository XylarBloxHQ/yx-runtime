#include <cstdio>
#include <exception>
#include <stdexcept>
#include <typeinfo>
#include <typeindex>
#include <new>
#include <string>
#include <cstring>
#include <cstdlib>
#include <functional>
#include <memory>

#define P(...) (printf(__VA_ARGS__), puts(""))

struct D {
    const char *n;

    D(const char *n) : n(n) {}

    ~D() {
        P("~%s", n);
    }
};

struct A {
    virtual ~A() {}

    int a = 1;
};

struct B {
    virtual ~B() {}

    int b = 2;
};

struct C : A, B {
    int c = 3;
};

struct V {
    virtual ~V() {}

    int v = 4;
};

struct L : virtual V {
    int l = 5;
};

struct R : virtual V {
    int r = 6;
};

struct Z : L, R {
    int z = 7;
};

struct Hidden : private A, public B {
    A *up() {
        return this;
    }
};

struct T1 : A {
    int t = 8;
};

struct T2 : A {
    int t = 9;
};

struct Twice : T1, T2 {
    int w = 10;
};

struct Other {
    virtual ~Other() {}
};

struct Big {
    char x[600];

    Big() {
        memset(x, 7, sizeof x);
    }
};

void *volatile sink;

enum E { one = 1, two };
enum class F : short { x = 5 };

__attribute__((noinline)) void deep(int n, int what) {
    D d(n % 2 ? "odd" : "even");
    if (n) {
        deep(n - 1, what);
        return;
    }
    switch (what) {
    case 0:
        throw 42;
    case 1:
        throw std::runtime_error("run");
    case 2:
        throw C();
    case 3:
        throw Z();
    case 4:
        throw "text";
    case 5:
        throw new C();
    case 6:
        throw Hidden();
    case 7:
        throw nullptr;
    case 8:
        throw Twice();
    case 9:
        throw Big();
    case 10:
        throw two;
    case 11:
        throw F::x;
    case 12:
        throw 1.5;
    case 13:
        throw 'c';
    case 14:
        throw 7L;
    case 15:
        throw 2.5L;
    case 16:
        throw std::string("a string that is longer than the short form holds");
    case 17:
        throw &D::n;
    }
}

void one_of(int w) {
    try {
        deep(2, w);
    } catch (int i) {
        P("int %d", i);
    } catch (std::logic_error &) {
        P("logic");
    } catch (const std::exception &e) {
        P("exception %s %s", e.what(), typeid(e).name());
    } catch (Z &z) {
        P("Z %d %d", z.v, z.z);
    } catch (B &b) {
        P("B %d", b.b);
    } catch (A &a) {
        P("A %d", a.a);
    } catch (const B *b) {
        P("const B* %d", b ? b->b : -1);
        delete b;
    } catch (const char *s) {
        P("char* %s", s);
    } catch (Big b) {
        P("Big %d", b.x[599]);
    } catch (E e) {
        P("E %d", e);
    } catch (F f) {
        P("F %d", (int)f);
    } catch (double d) {
        P("double %g", d);
    } catch (long l) {
        P("long %ld", l);
    } catch (std::string s) {
        P("string %s", s.c_str());
    } catch (void *p) {
        P("void* %d", p == nullptr);
    } catch (...) {
        P("other %s", std::current_exception() ? "yes" : "no");
    }
    P("%d in flight", std::uncaught_exceptions());
}

struct Counter {
    ~Counter() {
        P("uncaught %d", std::uncaught_exceptions());
        try {
            throw 1;
        } catch (int) {
            P("inner %d", std::uncaught_exceptions());
        }
    }
};

struct Copies {
    static int made, gone;

    Copies() {
        made++;
    }

    Copies(const Copies &) {
        made++;
    }

    ~Copies() {
        gone++;
    }
};

int Copies::made;
int Copies::gone;

struct Try {
    D d{"member"};
    std::string s;
    Try(bool x) try : s(x ? throw std::out_of_range("in constructor") : "fine") {
    } catch (std::exception &e) {
        P("function try %s", e.what());
    }
};

int once(int fail) {
    static int tries = 0;
    tries++;

    struct S {
        S(int f) {
            if (f)
                throw f;
        }
    };

    static S s(fail);
    return tries;
}

struct Arr {
    static int left;

    Arr() {
        if (left-- == 0)
            throw 3;
        P("made");
    }

    ~Arr() {
        P("gone");
    }
};

int Arr::left = 2;

int main(int argc, char **argv) {
    if (argc > 1) {
        std::set_terminate([] {
            P("terminate");
            try {
                if (auto e = std::current_exception())
                    std::rethrow_exception(e);
                P("nothing");
            } catch (std::exception &e) {
                P("because of %s", e.what());
            } catch (...) {
                P("because of something");
            }
            fflush(stdout);
            _Exit(9);
        });

        switch (argv[1][0]) {
        case 'u':
            throw std::runtime_error("uncaught");
        case 'n':
            [&]() noexcept {
                deep(1, 0);
            }();
            break;
        case 'r':
            throw;
        case 'd':
            std::set_terminate(nullptr);
            throw std::runtime_error("default");
        case 't':
            std::terminate();
        }
    }

    for (int i = 0; i < 18; i++)
        if (i != 15 && i != 17)
            one_of(i);
    try {
        deep(0, 15);
    } catch (long double d) {
        P("long double %Lg", d);
    }
    try {
        deep(0, 17);
    } catch (const char *const D::*p) {
        D x("mp");
        P("member pointer %s", x.*p);
    }
    try {
        deep(0, 2);
    } catch (C c) {
        P("C %d %d %d", c.a, c.b, c.c);
    }
    try {
        throw static_cast<int (*)(int)>(once);
    } catch (int (*f)(int)) {
        P("function pointer %d", f == once);
    }
    try {
        int x = 5;
        throw &x;
    } catch (const void *p) {
        P("const void* %d", *(const int *)p);
    }
    try {
        try {
            deep(1, 1);
        } catch (std::exception &e) {
            P("again");
            throw;
        }
    } catch (std::runtime_error &e) {
        P("twice %s", e.what());
    }
    try {
        Counter c;
        throw 1;
    } catch (int) {
        P("done");
    }
    {
        std::exception_ptr p, q;
        try {
            throw Copies();
        } catch (...) {
            p = std::current_exception();
        }
        q = p;
        p = nullptr;
        P("copies %d %d", Copies::made, Copies::gone);
        try {
            std::rethrow_exception(q);
        } catch (Copies &) {
            P("rethrown");
        }
        P("equal %d %d", p == q, q != nullptr);
    }

    P("copies left %d", Copies::made - Copies::gone);
    {
        auto p = std::make_exception_ptr(std::invalid_argument("made"));
        try {
            std::rethrow_exception(p);
        } catch (std::logic_error &e) {
            P("%s", e.what());
        }
    }

    try {
        try {
            throw std::runtime_error("inner");
        } catch (...) {
            std::throw_with_nested(std::logic_error("outer"));
        }
    } catch (std::exception &e) {
        P("%s", e.what());
        try {
            std::rethrow_if_nested(e);
        } catch (std::exception &i) {
            P("nested %s", i.what());
        }
    }

    try {
        Try t(true);
    } catch (std::out_of_range &e) {
        P("after constructor %s", e.what());
    }
    {
        Try t(false);
        P("%s", t.s.c_str());
    }

    for (int i = 0; i < 3; i++)
        try {
            P("once %d", once(i == 0 ? 11 : 0));
        } catch (int e) {
            P("once failed %d", e);
        }
    try {
        new Arr[4];
    } catch (int i) {
        P("array %d", i);
    }
    try {
        volatile size_t n = size_t(-1) / 2;
        char *p = new char[n];
        P("%p", p);
    } catch (std::bad_alloc &e) {
        P("bad_alloc");
    }
    try {
        volatile long n = -5;
        sink = new int[n];
    } catch (std::bad_alloc &) {
        P("bad length");
    }
    P("nothrow %d", [](volatile size_t k) {
        sink = new (std::nothrow) char[k];
        return sink == nullptr;
    }(size_t(-1) / 4));
    C c;
    A *a = &c;
    B *b = &c;
    P("%d %d %d", dynamic_cast<C *>(b) == &c, dynamic_cast<B *>(a) == b, dynamic_cast<A *>(b) == a);
    P("void %d", dynamic_cast<void *>(b) == &c);
    Other o;
    Other *op = &o;
    P("other %d", dynamic_cast<A *>(op) == nullptr);
    Z z;
    V *v = &z;
    P("virtual %d %d %d %d", dynamic_cast<Z *>(v) == &z, dynamic_cast<L *>(v) == (L *)&z,
      dynamic_cast<R *>(v) == (R *)&z, dynamic_cast<R *>((L *)&z) == (R *)&z);
    Hidden h;
    B *hb = &h;
    P("private %d %d", dynamic_cast<A *>(hb) == nullptr, dynamic_cast<Hidden *>(h.up()) == nullptr);
    Twice w;
    T1 *t1 = &w;
    T2 *t2 = &w;
    A *a1 = t1, *a2 = t2;
    P("twice %d %d %d %d", dynamic_cast<T2 *>(a1) == t2, dynamic_cast<T1 *>(a2) == t1,
      dynamic_cast<Twice *>(a2) == &w,
      dynamic_cast<A *>(dynamic_cast<Twice *>(a1) ? (T1 *)&w : nullptr) == a1);
    try {
        (void)dynamic_cast<C &>(*a1);
    } catch (std::bad_cast &) {
        P("bad_cast");
    }
    try {
        A *none = nullptr;
        asm("" : "+r"(none));
        P("%s", typeid(*none).name());
    } catch (std::bad_typeid &) {
        P("bad_typeid");
    }
    P("%s %s %s %s %s", typeid(*a).name(), typeid(int).name(), typeid(const char *).name(),
      typeid(std::nullptr_t).name(), typeid(__int128).name());
    P("%d %d", typeid(*a) == typeid(C), typeid(*b) == typeid(B));
    P("%d", std::type_index(typeid(int)) == std::type_index(typeid(const int)));
    try {
        std::function<int()> f;
        f();
    } catch (std::bad_function_call &e) {
        P("bad_function_call");
    }
    try {
        std::shared_ptr<int> s(std::weak_ptr<int>{});
    } catch (std::bad_weak_ptr &e) {
        P("%s", e.what());
    }
    int n = 0;
    for (int i = 0; i < 20000; i++)
        try {
            if (i % 2)
                throw i;
            n++;
        } catch (int k) {
            n += k & 1;
        }
    P("many %d", n);
}
