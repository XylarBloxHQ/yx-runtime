#include <cstdio>
#include <iostream>
#include <sstream>
#include <fstream>
#include <iomanip>
#include <locale>
#include <limits>
#include <cmath>
#include <string>
#include <vector>
#include <iterator>
#include <cstring>

#define P(...) (printf(__VA_ARGS__), puts(""), fflush(stdout))

typedef std::ios_base F;

static std::string flagname(F::fmtflags f) {
    std::string s;
    if (f & F::hex)
        s += "x";
    if (f & F::oct)
        s += "o";
    if (f & F::dec)
        s += "d";
    if (f & F::showbase)
        s += "#";
    if (f & F::showpos)
        s += "+";
    if (f & F::uppercase)
        s += "U";
    if (f & F::left)
        s += "<";
    if (f & F::right)
        s += ">";
    if (f & F::internal)
        s += "=";
    if (f & F::fixed)
        s += "f";
    if (f & F::scientific)
        s += "e";
    if (f & F::showpoint)
        s += ".";
    if (f & F::boolalpha)
        s += "b";
    return s;
}

struct Dots : std::numpunct<char> {
    char do_thousands_sep() const {
        return '.';
    }

    char do_decimal_point() const {
        return ',';
    }

    std::string do_grouping() const {
        return "\3";
    }

    std::string do_truename() const {
        return "wahr";
    }

    std::string do_falsename() const {
        return "falsch";
    }
};

struct Odd : std::numpunct<char> {
    std::string do_grouping() const {
        return "\1\2\3";
    }

    char do_thousands_sep() const {
        return '\'';
    }
};

static const char *st(std::ios &s) {
    static char b[8];
    sprintf(b, "%d%d%d%d", s.good(), s.eof(), s.fail(), s.bad());
    return b;
}

template <class T>

void in(const char *text, F::fmtflags f = F::dec, bool dots = false) {
    std::istringstream s(text);
    if (dots)
        s.imbue(std::locale(s.getloc(), new Dots));
    s.flags(f | F::skipws);
    T v{};
    if (std::is_floating_point<T>::value)
        v = 77;
    s >> v;
    auto state = s.rdstate();
    s.clear();
    std::string rest;
    std::getline(s, rest, '\0');
    std::ostringstream o;
    o << std::setprecision(17) << v;
    P("in %s [%s]%s = %s state %d rest [%s]", typeid(T).name(), text, flagname(f).c_str(),
      o.str().c_str(), (int)state, rest.c_str());
}

struct Up : std::streambuf {
    std::string s;

    int overflow(int c) override {
        if (c != EOF)
            s += toupper(c);
        return c;
    }

    int sync() override {
        s += "|";
        return 0;
    }
};

struct Few : std::streambuf {
    char b[4];
    const char *p;

    Few(const char *p) : p(p) {}

    int underflow() override {
        int n = 0;
        while (n < 3 && *p)
            b[n++] = *p++;
        setg(b, b, b + n);
        return n ? (unsigned char)b[0] : EOF;
    }
};

struct Throws : std::streambuf {
    int overflow(int) override {
        throw 5;
    }

    int underflow() override {
        throw 6;
    }
};

struct Pt {
    int x, y;
};

std::ostream &operator<<(std::ostream &o, Pt p) {
    return o << '(' << p.x << ", " << p.y << ')';
}

std::istream &operator>>(std::istream &i, Pt &p) {
    char a, b, c;
    return i >> a >> p.x >> b >> p.y >> c;
}

int main(int argc, char **argv) {
    if (argc > 1) {
        std::string a;
        int n;
        std::cin >> a >> n;
        std::cout << a << n * 2 << std::endl;
        std::getline(std::cin, a);
        while (std::getline(std::cin, a))
            std::cout << '<' << a << ">\n";
        std::cerr << "err " << 5 << '\n';
        std::clog << "log\n";
        std::wcout << L"wide \u00e4 " << 7 << std::endl;
        return std::cin.eof() ? 0 : 1;
    }

    const F::fmtflags bases[] = {F::dec, F::hex, F::oct},
                      adj[] = {F::fmtflags(0), F::left, F::right, F::internal},
                      extra[] = {F::fmtflags(0), F::showbase, F::showpos,
                                 F::showbase | F::uppercase | F::showpos};
    for (auto b : bases)
        for (auto a : adj)
            for (auto e : extra) {
                std::ostringstream o;
                o.flags(b | a | e);
                o << std::setfill('*') << std::setw(12) << 1234 << '|' << std::setw(12) << -77
                  << '|' << std::setw(9) << (short)-3 << '|' << 0 << '|' << std::setw(3)
                  << 4000000000u << '|' << std::numeric_limits<long long>::min() << '|' << ~0ull
                  << '|' << (unsigned short)65535 << '|' << std::setw(6) << 'c' << '|'
                  << std::setw(5) << "ab" << '|' << -5LL << '|' << 5ull << '|' << std::setw(8)
                  << true;
                P("%s %s", flagname(o.flags()).c_str(), o.str().c_str());
            }
    const double ds[] = {
        0,        -0.0,      1,   0.5,    1.0 / 3, 123456789,  1e100,  1.5e-7,
        -2.25,    999998.5,  1e6, 123456, 0.0001,  0.00001234, 5e-324, 1.7976931348623157e308,
        INFINITY, -INFINITY, 2.5, 3.5,    0.125,   1e21,       100,    1e5};
    const F::fmtflags fl[] = {F::fmtflags(0), F::fixed, F::scientific, F::fixed | F::scientific};
    for (auto f : fl)
        for (int p : {6, 0, 1, 3, 17, 25})
            for (auto e : {F::fmtflags(0), F::showpoint, F::showpos | F::uppercase}) {
                std::ostringstream o;
                o.flags(f | e);
                o.precision(p);
                for (double d : ds)
                    if (!(d > 0 && d < 1e-300 && f == fl[3]))
                        o << d << ' ';
                o << 1.5f << ' ' << 0.1f;
                std::string s = o.str();
                unsigned h = 5381;
                for (char c : s)
                    h = h * 33 + (unsigned char)c;
                P("%s %d %08x %s", flagname(f | e).c_str(), p, h, s.substr(0, 150).c_str());
            }
    {
        std::ostringstream o;
        o << std::setw(15) << std::left << 1.5 << '|' << std::setw(15) << std::right << -1.5 << '|'
          << std::internal << std::setw(15) << -1.5 << '|' << std::setw(12) << INFINITY << '|'
          << std::showpos << std::setw(12) << 2.0 << '|' << std::hexfloat << std::setw(16) << 1.0;
        P("%s", o.str().c_str());
        o.str("");
        o << std::noshowpos << std::defaultfloat << 0.1L << ' ' << std::fixed
          << std::setprecision(3) << 3.14159L << ' ' << std::scientific << 12345.678L << ' '
          << std::defaultfloat << 1e300L * 10;
        P("%s", o.str().c_str());
        o.str("");
        o << std::boolalpha << std::setw(8) << true << '|' << std::setw(3) << 1 << '|' << true
          << ' ' << false << std::noboolalpha << true << ' ' << (void *)0x1234;
        P("%s", o.str().c_str());
    }

    {
        std::ostringstream o;
        std::locale l(std::locale::classic(), new Dots);
        o.imbue(l);
        o << 1234567 << ' ' << -12 << ' ' << 123 << ' ' << 1234.5 << ' ' << std::fixed
          << 9876543.125 << ' ' << std::hex << std::showbase << 0xabcdef0 << std::dec << ' '
          << std::boolalpha << true << false << ' ' << std::setw(15) << std::setfill('_')
          << std::internal << -1234567 << ' ' << 0u;
        P("%s", o.str().c_str());
        std::ostringstream p;
        p.imbue(std::locale(std::locale::classic(), new Odd));
        p << 123456789012 << ' ' << 12 << ' ' << 1;
        P("%s", p.str().c_str());
        P("facets %d %d", std::has_facet<std::numpunct<char>>(l),
          std::use_facet<std::numpunct<char>>(l).decimal_point());
        std::locale m = l;
        P("same %d %d %s", m == l, l == std::locale::classic(),
          std::locale::classic().name().c_str());
    }

    for (const char *t : {"42", "-42", "+7 x", "  12abc", "", " ", "abc", "99999999999999999999",
                          "-99999999999999999999", "0x1f", "077", "1.234.567", "32768", "-32769",
                          "65536", "4294967296", "2147483648", "-2147483649", "-1"}) {
        in<int>(t);
        in<short>(t);
        in<unsigned>(t);
        in<unsigned short>(t);
        in<long long>(t);
        in<unsigned long long>(t);
        in<int>(t, F::hex);
        in<int>(t, F::oct);
        in<int>(t, F::fmtflags(0));
        in<int>(t, F::dec, true);
        in<bool>(t);
    }

    for (const char *t :
         {"3.5", "-1e3x", "1e", "1e+", ".5", "5.", ".", "-", "1e999", "-1e999", "0x1p3", "abc",
          "1,5", "1.234,5", "12 34", "+2.5e-3", "0.1", "123456789.123456789", "e5"}) {
        in<double>(t);
        in<float>(t);
        in<double>(t, F::dec, true);
        in<long double>(t);
    }

    for (const char *t : {"true", "false", "tru", "fals", "truex", "1", "2", "0"}) {
        in<bool>(t, F::boolalpha);
        in<bool>(t);
    }
    in<bool>("wahr", F::boolalpha, true);
    in<bool>("fa", F::boolalpha, true);
    {
        std::istringstream s("  hello world 12 3.5 (4, 5) x\nsecond line\n\nlast");
        std::string a, b;
        int i;
        double d;
        Pt p;
        char c;
        s >> a >> b >> i >> d >> p >> c;
        P("%s %s %d %g %d %d %c", a.c_str(), b.c_str(), i, d, p.x, p.y, c);
        int got = s.get();
        P("%d %d", got, s.peek());
        std::getline(s, a);
        P("[%s] %s", a.c_str(), st(s));
        std::getline(s, a);
        P("[%s]", a.c_str());
        std::getline(s, a);
        P("[%s] %s", a.c_str(), st(s));
        std::getline(s, a);
        P("%s", st(s));
        s.clear();
        s.seekg(2);
        s >> std::setw(3) >> a;
        P("%s %d", a.c_str(), (int)s.tellg());
        char buf[8];
        s.read(buf, 5);
        P("read %.5s %d", buf, (int)s.gcount());
        s.ignore(100, '\n');
        P("ignored %d", (int)s.gcount());
        s.getline(buf, 8);
        P("getline %s %d %s", buf, (int)s.gcount(), st(s));
        s.clear();
        s.getline(buf, 8);
        P("getline %s %d %s", buf, (int)s.gcount(), st(s));
        s.unget();
        s.putback('Z');
        P("putback %s", st(s));
        s.clear();
        s.seekg(0, std::ios::end);
        int at = s.tellg();
        got = s.get();
        P("end %d %d %s", at, got, st(s));
        s.clear();
        s.seekg(-4, std::ios::end);
        std::string all((std::istreambuf_iterator<char>(s)), {});
        P("%s", all.c_str());
        s.clear();
        s.seekg(3);
        s.get(buf, 5, 'w');
        P("get %s %d", buf, (int)s.gcount());
        s.read(buf, 100 < 8 ? 100 : 7);
        P("%d", s.good());
        s.ignore();
        P("ig %d", (int)s.gcount());
        s.seekg(1000);
        P("far %s %d", st(s), (int)s.tellg());
    }

    {
        Up u;
        std::ostream o(&u);
        o << "shout " << 12.5 << std::flush << " no" << std::endl << std::unitbuf << 'x' << "y";
        P("%s", u.s.c_str());
        Few f("one two three 44 5.5");
        std::istream i(&f);
        std::string w;
        int n;
        double d;
        i >> w;
        std::string x;
        i >> x;
        i >> w >> n >> d;
        P("%s %s %d %g %s", x.c_str(), w.c_str(), n, d, st(i));
        Few g("copy this buffer");
        std::ostringstream c;
        c << &g;
        P("%s %s", c.str().c_str(), st(c));
        c << (std::streambuf *)nullptr;
        P("%s", st(c));
        Few h("into");
        std::istream hi(&h);
        std::stringbuf sb;
        hi >> &sb;
        P("%s %s %d", sb.str().c_str(), st(hi), (int)hi.gcount());
    }
#ifndef GOLD
    {
        Throws t;
        std::ostream o(&t);
        o << 5 << "x";
        P("%s", st(o));
        o.clear();
        o.exceptions(F::badbit);
        try {
            o << 5;
        } catch (int i) {
            P("thrown %d %s", i, st(o));
        } catch (...) {
            P("other");
        }
        int v;
        try {
            std::istream i(&t);
            i >> v;
            P("%s", st(i));
        } catch (int i) {
            P("input throws %d", i);
        }
        try {
            std::istream i(&t);
            int c = i.get();
            P("%d %s", c, st(i));
        } catch (int i) {
            P("get throws %d", i);
        }
        std::istringstream s("x");
        s.exceptions(F::failbit);
        try {
            s >> v;
            P("no");
        } catch (F::failure &e) {
            P("failure %s %d", st(s), e.code() == std::io_errc::stream);
        }
        try {
            s.exceptions(F::goodbit);
            std::ios n(nullptr);
            P("%s", st(n));
            n.exceptions(F::badbit);
            P("no");
        } catch (std::ios::failure &) {
            P("null buffer");
        }
    }
#endif
    {
        std::ostringstream o;
        o.fill('#');
        o << std::hex << std::setw(4);
        std::ios c(nullptr);
        c.copyfmt(o);
        P("%d %c %d", (int)c.width(), c.fill(), !!(c.flags() & F::hex));
        int k = F::xalloc();
        o.iword(k) = 5;
        o.pword(k) = &o;
        o.iword(k + 20) = 9;
        P("%ld %d %ld", o.iword(k), o.pword(k) == &o, o.iword(k + 7));
        static int calls;
        o.register_callback([](F::event e, F &, int i) { calls += (int)e * 10 + i; }, 1);
        o.imbue(std::locale());
        P("calls %d", calls);
        std::ostringstream q;
        q.copyfmt(o);
        P("copied %ld %d", q.iword(k), calls);
        std::stringstream a("abc"), b("defg");
        a.swap(b);
        std::string s;
        a >> s;
        P("%s", s.c_str());
        std::stringstream m(std::move(b));
        m >> s;
        P("%s", s.c_str());
        auto *old = std::cout.rdbuf(a.rdbuf());
        a.clear();
        std::cout << "caught";
        std::cout.rdbuf(old);
        P("%s", a.str().c_str());
    }

    {
        std::wostringstream o;
        o << L"wide " << 42 << L' ' << 1.5 << ' ' << "narrow " << std::hex << std::showbase << 255
          << std::setw(8) << std::setfill(L'*') << 1 << std::boolalpha << true;
        std::wistringstream i(L"17 x 2.5 word");
        int n;
        wchar_t c;
        double d;
        std::wstring w;
        i >> n >> c >> d >> w;
        P("%ls %d %lc %g %ls", o.str().c_str(), n, c, d, w.c_str());
    }

    {
        auto &ct = std::use_facet<std::ctype<char>>(std::locale::classic());
        auto &wt = std::use_facet<std::ctype<wchar_t>>(std::locale::classic());
        std::string s = "Hello, World 42";
        ct.toupper(&s[0], &s[0] + s.size());
        P("%s", s.c_str());
        ct.tolower(&s[0], &s[0] + s.size());
        P("%s", s.c_str());
        unsigned h = 0;
        for (int c = 0; c < 128; c++) {
            typedef std::ctype_base B;
            int k = 0;
            for (auto m : {B::space, B::print, B::cntrl, B::upper, B::lower, B::alpha, B::digit,
                           B::punct, B::xdigit, B::blank, B::alnum, B::graph}) {
                h = h * 3 + ct.is(m, c);
                k = k * 2 + wt.is(m, c);
            }

            h ^= k;
        }

        P("ctype %08x %c %lc", h, ct.narrow('x', '?'), wt.widen('y'));
        const char *e = "abc 1";
        P("%d %d", (int)(ct.scan_is(std::ctype_base::space, e, e + 5) - e),
          (int)(ct.scan_not(std::ctype_base::alpha, e, e + 5) - e));
        auto &co = std::use_facet<std::collate<char>>(std::locale::classic());
        P("collate %d %d", co.compare(e, e + 2, e, e + 3),
          std::locale::classic()(std::string("b"), std::string("a")));
        std::tm t{};
        t.tm_year = 121;
        t.tm_mon = 6;
        t.tm_mday = 4;
        t.tm_hour = 5;
        t.tm_min = 6;
        t.tm_sec = 7;
        t.tm_wday = 0;
        t.tm_yday = 184;
        std::ostringstream o;
        o << std::put_time(&t, "%Y-%m-%d %H:%M:%S %a %A %b %B %j %y %I %p %% %D %T %e");
        P("%s", o.str().c_str());
        std::istringstream i("2020-02-29 13:14:15 Mar");
        std::tm u{};
        i >> std::get_time(&u, "%Y-%m-%d %H:%M:%S %b");
        P("%d %d %d %d %d %d %s", u.tm_year, u.tm_mon, u.tm_mday, u.tm_hour, u.tm_min, u.tm_sec,
          i.fail() ? "fail" : "ok");
        try {
            std::locale bad("no_such_locale");
            P("no");
        } catch (std::runtime_error &) {
            P("no such locale");
        }
    }

    {
        std::stringstream s;
        std::vector<int> v{3, 1, 2};
        std::copy(v.begin(), v.end(), std::ostream_iterator<int>(s, ","));
        P("%s", s.str().c_str());
        s.str("5 6 7");
        s.clear();
        std::vector<int> w((std::istream_iterator<int>(s)), {});
        P("%zu %d", w.size(), w[2]);
        std::ostringstream o;
        o << std::quoted("a \"b\"");
        std::string q;
        std::istringstream(o.str()) >> std::quoted(q);
        P("%s %s", o.str().c_str(), q.c_str());
    }

    P("end");
}
