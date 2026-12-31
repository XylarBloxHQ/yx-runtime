#include <cstdio>
#include <cstring>
#include <stdexcept>
#include <new>
#include <typeinfo>
#include <exception>
#include <system_error>
#include <future>
#include <regex>
#include <sstream>
#include <fstream>
#include <iostream>
#include <locale>
#include <chrono>
#include <string>
#include <streambuf>
#include <iomanip>
#include <ctime>

#define P(...) (printf(__VA_ARGS__), puts(""), fflush(stdout))
#define KEEP(x) asm volatile("" : : "r"(&x) : "memory")

template <class E>

struct Mine : E {
    std::string more;

    template <class... A>
    Mine(const char *m, A... a) : E(a...), more(m) {}

    Mine(const Mine &) = default;

    ~Mine() {}
};

template <class E, class B, class... A>

void own(const char *n, A... a) {
    try {
        throw Mine<E>("more text, long enough for its own memory", a...);
    } catch (B &b) {
        auto *m = dynamic_cast<Mine<E> *>(&b);
        P("%s: %s | %s | %d", n, dynamic_cast<std::exception &>(b).what(), m->more.c_str(),
          dynamic_cast<std::logic_error *>(&b) != nullptr);
    }
}

template <class E, class... A>

void copied(const char *n, A... a) {
    E *e = new E(a...);
    E f(*e);
    delete e;
    E g(f);
    g = f;
    KEEP(g);
    P("%s: %s", n, ((std::exception &)g).what());
}

template <class T>

struct Buf : std::basic_streambuf<T> {
    T b[8];

    Buf(T c) {
        for (auto &x : b)
            x = c;
        this->setg(b, b, b + 8);
        this->setp(b, b + 8);
    }

    void swap(Buf &o) {
        std::basic_streambuf<T>::swap(o);
    }
};

struct Facet : std::locale::facet {
    static std::locale::id id;
    int v;

    Facet(int v, size_t r = 0) : facet(r), v(v) {}

    ~Facet() {
        if (v < 3)
            P("facet gone %d", v);
    }
};

std::locale::id Facet::id;

struct Utf : std::codecvt<wchar_t, char, mbstate_t> {
    int do_length(state_type &s, const char *a, const char *e, size_t n) const override {
        return codecvt::do_length(s, a, e, n) + 100;
    }

    Utf() : codecvt(1) {}

    ~Utf() {}
};

int main(int argc, char **argv) {
    const std::string s = "a message from a std::string that is long";
    own<std::range_error, std::runtime_error>("range_error", s);
    own<std::domain_error, std::logic_error>("domain_error", "chars");
    own<std::overflow_error, std::runtime_error>("overflow_error", s);
    own<std::underflow_error, std::exception>("underflow_error", "chars");
    own<std::length_error, std::logic_error>("length_error", s);
    own<std::out_of_range, std::logic_error>("out_of_range", "x");
    own<std::invalid_argument, std::exception>("invalid_argument", s);
    own<std::runtime_error, std::exception>("runtime_error", s);
    own<std::logic_error, std::exception>("logic_error", s);
    own<std::bad_alloc, std::exception>("bad_alloc");
    own<std::bad_cast, std::exception>("bad_cast");
    own<std::bad_typeid, std::exception>("bad_typeid");
    own<std::bad_exception, std::exception>("bad_exception");
    own<std::exception, std::exception>("exception");
    auto ec = std::make_error_code(std::errc::no_such_file_or_directory);
    own<std::system_error, std::runtime_error>("system_error", ec, s);
    own<std::system_error, std::exception>("system_error", ec, "chars");
    own<std::system_error, std::exception>("system_error", ec);
    own<std::ios_base::failure, std::system_error>("failure", s, ec);
    own<std::ios_base::failure, std::exception>("failure", "f");
    copied<std::runtime_error>("runtime_error", s);
    copied<std::range_error>("range_error", "r");
    copied<std::overflow_error>("overflow_error", "o");
    copied<std::underflow_error>("underflow_error", "u");
    copied<std::domain_error>("domain_error", "d");
    copied<std::length_error>("length_error", "l");
    copied<std::bad_alloc>("bad_alloc");
    copied<std::system_error>("system_error", ec, s);
    copied<std::logic_error>("logic_error", s);
    P("%s | %s | %d %d %d", ec.message().c_str(), ec.category().name(),
      ec == std::errc::no_such_file_or_directory,
      std::error_code(2, std::system_category()) == std::errc::no_such_file_or_directory,
      std::error_code(2, std::system_category()) == ec);
    P("%s | %s", std::system_category().name(), std::system_category().message(13).c_str());
    P("%s %s", std::iostream_category().name(), std::future_category().name());
    for (int i : {1, 2, 3, 4})
        P("future %d: %s", i, std::future_error(std::future_errc(i)).what());
    P("%s", std::iostream_category().message(1).c_str());
    for (int i = 1; i < 14; i++)
        P("regex %d: %s", i, std::regex_error(std::regex_constants::error_type(i)).what());
    try {
        throw 5ul;
    } catch (unsigned long u) {
        P("%lu", u);
    }
    P("%s %s %s", typeid(void).name(), typeid(unsigned long).name(),
      typeid(std::bad_exception).name());
    std::string c = "prefix/" + s;
    P("%s", c.c_str());
    P("%s %s %s %s %s", std::to_string(1.5).c_str(), std::to_string(0.1f).c_str(),
      std::to_string(-1e20).c_str(), std::to_string(1e300).substr(0, 20).c_str(),
      std::to_string(0.0000001).c_str());
    P("%g %llu %c", std::stof(std::string("2.75e2")),
      std::stoull(std::string("18446744073709551615")), s.at(3));
    std::string part(s, 2, 7), tail(s, 30);
    std::wstring w(L"wide text here"), wp(w, 5, 4);
    P("%s %s %ls", part.c_str(), tail.c_str(), wp.c_str());
    {
        Buf<char> a('a'), b('b');
        a.sbumpc();
        a.swap(b);
        P("%d %d", (int)a.in_avail(), (int)b.in_avail());
        Buf<wchar_t> x(L'x'), y(L'y');
        y.sbumpc();
        x.swap(y);
        P("%d %d", (int)x.in_avail(), (int)y.in_avail());
    }

    {
        std::ostringstream o;
        o.write("bin\0ary", 7).write("", 0);
        size_t z = 12345678901234567890ull;
        o << z;
        P("%zu", o.str().size());
        std::istringstream i("12345678901234567890 7");
        size_t r;
        i >> r;
        P("%zu", r);
        std::wstringstream v;
        v.write(L"0123456789", 10);
        wchar_t b[5] = {};
        v.seekg(3);
        v.read(b, 4);
        P("%ls %d", b, (int)v.tellg());
        v.seekg(-2, std::ios::end);
        v.read(b, 2);
        P("%lc %d", b[0], (int)v.gcount());
        v.seekp(1);
        v << L'Z';
        P("%ls %d", v.str().c_str(), (int)v.tellp());
        auto pos = v.tellg();
        v.seekg(pos - std::streamoff(3));
        P("%d", (int)v.get());
        std::stringstream n;
        n << "x y";
        std::string t;
        n >> t;
        n.seekg(0);
        std::getline(n, t);
        P("%s", t.c_str());
    }

    {
        std::promise<void> p;
        auto f = p.get_future();
        auto g = std::move(f);
        P("%d %d", f.valid(), g.valid());
        p.set_value();
        g.get();
        P("%d", g.valid());
        std::packaged_task<void()> k([] {});
        auto kf = k.get_future();
        k();
        kf.wait();
        kf.get();
        P("task");
        auto a = std::async(std::launch::async, [] {});
        a.get();
    }

    {
        std::locale l(std::locale(), new Facet(1));
        P("%d %d", std::has_facet<Facet>(l), std::use_facet<Facet>(l).v);
        {
            std::locale m(l, new Facet(2));
            std::locale n = m;
            l = n;
            P("%d", std::use_facet<Facet>(l).v);
        }

        l = std::locale::classic();
        P("%d", std::has_facet<Facet>(l));
        std::locale q = std::locale::global(std::locale(std::locale(), new Facet(3)));
        std::ostringstream o;
        P("%d", std::has_facet<Facet>(o.getloc()));
        std::locale::global(q);
    }

    {
        std::string u = "h\xc3\xa9llo \xe2\x82\xac \xf0\x9f\x98\x80";
        auto &f = std::use_facet<std::codecvt<char16_t, char, mbstate_t>>(std::locale::classic());
        char16_t to[20];
        char16_t *te;
        const char *fe;
        mbstate_t st{};
        auto r = f.in(st, u.data(), u.data() + u.size(), fe, to, to + 20, te);
        P("%d %d %d %x", (int)r, (int)(fe - u.data()), (int)(te - to), to[1]);
        auto &g = std::use_facet<std::codecvt<char32_t, char, mbstate_t>>(std::locale::classic());
        char32_t t4[20], *t4e;
        r = g.in(st, u.data(), u.data() + u.size() - 1, fe, t4, t4 + 20, t4e);
        P("%d %d %d", (int)r, (int)(fe - u.data()), (int)(t4e - t4));
        char out[8], *oe;
        const char32_t *ce;
        r = g.out(st, t4, t4e, ce, out, out + 8, oe);
        P("%d %d %d", (int)r, (int)(ce - t4), (int)(oe - out));
        const char *abc = "abc";
        Utf z;
        mbstate_t zs{};
        std::codecvt<wchar_t, char, mbstate_t> &zc = z;
        P("%d %d", zc.length(zs, abc, abc + 3, 100), zc.always_noconv());
    }

    {
        using namespace std::chrono;
        auto t = system_clock::from_time_t(1600000000);
        P("%lld", (long long)duration_cast<seconds>(t.time_since_epoch()).count());
        time_t k = system_clock::to_time_t(t);
        std::tm *g = gmtime(&k);
        std::ostringstream o;
        o << std::put_time(g, "%F %T");
        P("%s", o.str().c_str());
    }

    if (argc > 1) {
        {
            std::wofstream o(argv[1]);
            o << L"plain " << 12 << std::endl;
            P("%d", o.good());
        }

        std::wifstream i(argv[1]);
        std::wstring a;
        int n;
        i >> a >> n;
        P("%ls %d", a.c_str(), n);
        remove(argv[1]);
    }

    P("end");
}
