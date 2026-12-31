#include <cstdio>
#include <cstdlib>
#include <cstdint>
#include <cmath>
#include <string>
#include <vector>
#include <deque>
#include <list>
#include <map>
#include <set>
#include <unordered_map>
#include <unordered_set>
#include <algorithm>
#include <functional>
#include <regex>
#include <random>
#include <limits>
#include <memory>
#include <bitset>
#include <charconv>
#include <typeinfo>
#include <any>
#include <variant>
#include <optional>
#include <new>
#include <cxxabi.h>

#define P(...) (printf(__VA_ARGS__), puts(""), fflush(stdout))

template <class T>

T make(unsigned r) {
    return (T)(r * 2654435761u);
}

template <>

float make<float>(unsigned r) {
    return (int)(r * 2654435761u) / 1000.f;
}

template <>

double make<double>(unsigned r) {
    return (int)(r * 2654435761u) / 3.0;
}

template <class T>

bool sorts() {
    std::mt19937 r(3);
    for (int n : {0, 1, 2, 3, 4, 5, 6, 7, 8, 20, 31, 100, 1000, 20000})
        for (int kind = 0; kind < 4; kind++) {
            std::vector<T> v(n);
            for (int i = 0; i < n; i++)
                v[i] = kind == 0   ? make<T>(r())
                       : kind == 1 ? T(i % 100)
                       : kind == 2 ? T((n - i) % 120)
                                   : T(r() % 3);
            std::multiset<T> m(v.begin(), v.end());
            std::sort(v.begin(), v.end());
            if (!std::is_sorted(v.begin(), v.end()) || !std::equal(v.begin(), v.end(), m.begin()))
                return false;
        }
    return true;
}

static void re(const char *pat, const char *text,
               std::regex::flag_type f = std::regex::ECMAScript) {
    try {
        std::regex r(pat, f);
        std::string s = text;
        std::smatch m;
        bool full = std::regex_match(s, r);
        std::string o;
        auto b = std::sregex_iterator(s.begin(), s.end(), r);
        for (auto i = b; i != std::sregex_iterator(); ++i) {
            o += "[";
            for (auto &g : *i)
                o += (g.matched ? g.str() : "-") + "|";
            o += "]";
        }

        P("/%s/ %s %d %s -> %s", pat, text, full, o.c_str(),
          std::regex_replace(s, r, "<$&>").c_str());
    } catch (std::regex_error &e) {
        namespace c = std::regex_constants;
        int k = 0, i = 1;
        for (auto x :
             {c::error_collate, c::error_ctype, c::error_escape, c::error_backref, c::error_brack,
              c::error_paren, c::error_brace, c::error_badbrace, c::error_range, c::error_space,
              c::error_badrepeat, c::error_complexity, c::error_stack}) {
            if (e.code() == x)
                k = i;
            i++;
        }

        P("/%s/ error %d", pat, k);
    }
}

namespace deep {

struct Thing {
    template <class T>
    struct In {
        virtual ~In() {}
    };
};
}

int main() {
    P("sort %d%d%d%d%d%d%d%d%d%d%d%d%d", sorts<char>(), sorts<signed char>(),
      sorts<unsigned char>(), sorts<short>(), sorts<unsigned short>(), sorts<int>(),
      sorts<unsigned>(), sorts<long>(), sorts<unsigned long>(), sorts<long long>(),
      sorts<unsigned long long>(), sorts<float>(), sorts<double>());
    {
        std::vector<wchar_t> w{3, 1, 2};
        std::sort(w.begin(), w.end());
        P("%d%d%d", (int)w[0], (int)w[1], (int)w[2]);
        std::vector<double> d{3, NAN, 1, INFINITY, -INFINITY, 0, NAN, 2};
        std::sort(d.begin(), d.end());
        P("sorted with NaN: no crash");
    }

    {
        std::unordered_map<std::string, int> m;
        for (int i = 0; i < 5000; i++)
            m["key " + std::to_string(i * 7919 % 5000)] += i;
        long s = 0;
        for (auto &x : m)
            s += x.second * (long)x.first.size();
        P("map %zu %ld %d %d", m.size(), s, m["key 17"], m.count("nothing"));
        for (int i = 0; i < 4990; i++)
            m.erase("key " + std::to_string(i));
        P("left %zu %d", m.size(), m.at("key 4995"));
        try {
            m.at("gone");
        } catch (std::out_of_range &) {
            P("out of range");
        }
        m.rehash(3);
        m.reserve(100000);
        P("%d", m.bucket_count() >= 100000);
        std::unordered_set<void *> ps;
        for (int i = 0; i < 1000; i++)
            ps.insert((void *)(uintptr_t)(i * 64));
        P("%zu %zu", ps.size(), ps.count((void *)640));
    }

    {
        std::map<int, std::string> m;
        std::mt19937 r(5);
        for (int i = 0; i < 3000; i++) {
            int k = r() % 500;
            if (r() % 3)
                m[k] = std::to_string(i);
            else
                m.erase(k);
        }

        long s = 0;
        for (auto &x : m)
            s = s * 31 + x.first + std::stol(x.second);
        P("tree %zu %ld", m.size(), s);
        std::set<std::string> t{"b", "a", "c"};
        P("%s %s", t.begin()->c_str(), t.rbegin()->c_str());
        std::deque<int> d;
        for (int i = 0; i < 3000; i++) {
            d.push_back(i);
            if (i % 3 == 0)
                d.pop_front();
            d.push_front(-i);
        }

        P("deque %zu %d %d %d", d.size(), d.front(), d.back(), d[1234]);
        std::list<int> l{4, 1, 3};
        l.sort();
        l.reverse();
        P("list %d", l.front());
        try {
            std::vector<int> v;
            v.reserve(~size_t(0) / 2);
        } catch (std::length_error &) {
            P("length_error");
        }
        try {
            std::vector<int>(3).at(3);
        } catch (std::out_of_range &) {
            P("vector at");
        }
        try {
            std::bitset<8> b("012");
        } catch (std::invalid_argument &) {
            P("bitset");
        }
    }

    re("(\\w+)@(\\w+)\\.com", "write to joe@example.com or ann@test.com now");
    re("^\\s*(\\d+)(?:\\.(\\d+))?\\s*$", " 12.50 ");
    re("[[:alpha:]]+[[:digit:]]*", "abc12 de 3f");
    re("a.c", "abc a\nc a\rc axc");
    re("[^a-c[:space:]]+", "abcd efg cab");
    re("(a|ab)(c|bcd)(d*)", "abcd");
    re("(.*?)-(\\1)", "ab-ab x");
    re("\\bfoo\\b", "foo food foo");
    re("x{2,3}", "x xx xxx xxxx");
    re("[[.hyphen.]x]+", "a-x-b");
    re("[[.tilde.][.a.]]", "~a");
    re("[[=a=]b]", "aåb");
    re("colou?r", "Color COLOUR color", std::regex::icase);
    re("[[:upper:]]+", "ABcdEF");
    re("[[:lower:]]", "aB", std::regex::icase);
    re("(?=ab)a", "ab ac");
    re("(?!ab)a.", "ab ac");
    re("\\x41\\u0042\\cJ?", "AB");
    re("[\\w-]+", "a_b-c d");
    re("\\W+", "a, b");
    re("a+b*", "aab b ab", std::regex::extended);
    re("\\(a\\)\\1", "aa a", std::regex::basic);
    re("a|b\nc", "a b c", std::regex::egrep);
    for (const char *bad : {"(", ")", "[a", "a{2", "a{3,1}", "*", "\\", "[z-a]", "[[:nope:]]",
                            "[[.nope.]]", "(?<x>a)", "\\2(a)", "a**"})
        re(bad, "x");
    {
        std::wregex w(L"(\\w+) (\\d+)");
        std::wsmatch m;
        std::wstring s = L"port 8080";
        bool ok = std::regex_search(s, m, w);
        P("wide %d %ls", ok, m[2].str().c_str());
        std::cmatch c;
        std::regex ow("o w");
        ok = std::regex_search("hello world", c, ow);
        P("search %d %ld %s", ok, (long)c.position(), c.suffix().str().c_str());
        std::string t = "a,b;c";
        std::regex sep("[,;]");
        std::string o;
        for (std::sregex_token_iterator i(t.begin(), t.end(), sep, -1), e; i != e; ++i)
            o += i->str() + " ";
        P("%s", o.c_str());
        std::regex r("X", std::regex::icase);
        auto q = r;
        P("%d", std::regex_match("x", q));
    }

    {
        std::random_device d;
        unsigned a = d(), b = d(), c = d();
        P("random %d %d", a != b || b != c, d.min() == 0);
        std::mt19937_64 e(5);
        e.discard(1000);
        std::uniform_int_distribution<int> u(1, 6);
        int bad = 0;
        for (int i = 0; i < 1000; i++) {
            int x = u(e);
            bad += x < 1 || x > 6;
        }
        std::mt19937_64 e2(5);
        P("%d %llu", bad, (unsigned long long)e2());
        try {
            std::random_device x("/no/such");
        } catch (std::runtime_error &) {
            P("no such device");
        }
    }

    {
        alignas(64) char buf[256];
        void *p = buf + 1;
        size_t n = 255;
        void *q = std::align(32, 100, p, n);
        size_t left = n;
        P("align %d %zu %d", q == buf + 32, left, std::align(64, 1000, p, n) == nullptr);

        struct alignas(128) Wide {
            char c[128];
        };

        auto *w = new Wide[3];
        P("%d", (uintptr_t)w % 128 == 0);
        delete[] w;
        char b[40];
        auto r = std::to_chars(b, b + 40, 123456789012345LL);
        P("%.*s", int(r.ptr - b), b);
        int v;
        auto fr = std::from_chars("77x", "77x" + 3, v);
        P("%d %c", v, *fr.ptr);
        std::hash<std::string> h;
        P("%d %d", h("abc") == h(std::string("abc")), h("abc") != h("abd"));
        P("%d %d", std::hash<double>()(0.0) == std::hash<double>()(-0.0),
          std::hash<float>()(1.f) != std::hash<float>()(2.f));
    }

    {
        try {
            std::any_cast<int>(std::any(2.5));
        } catch (std::bad_any_cast &e) {
            P("bad_any_cast");
        }
        try {
            std::get<int>(std::variant<int, double>(2.5));
        } catch (std::bad_variant_access &e) {
            P("bad_variant_access");
        }
        try {
            std::optional<int>().value();
        } catch (std::bad_optional_access &e) {
            P("bad_optional_access");
        }
        using namespace std::placeholders;
        auto f = std::bind([](int a, int b, int c) { return a * 100 + b * 10 + c; }, _2, 5, _1);
        P("bind %d", f(1, 2));
        std::function<int(int)> g = [&](int x) {
            return x + (int)sizeof f;
        };
        auto k = g;
        P("function %d", k(1) == g(1));
    }

    int st = 9;
    const char *names[] = {typeid(int).name(),
                           typeid(deep::Thing::In<int (*)(char, ...)>).name(),
                           "_Z3fooiPKcRSt6vectorIiSaIiEE",
                           "_ZN4deep5ThingC1Ev",
                           "_ZNK4deep5ThingcvbEv",
                           "_ZTVN4deep5ThingE",
                           "_ZThn16_N4deep5ThingD0Ev",
                           "_ZN12_GLOBAL__N_11fEv",
                           "_Z1fIiEvT_",
                           "_Z1fIJidEEvDpT_",
                           "_ZZ4mainE1x_0",
                           "_ZZN1A1bEvENKUliE_clEi",
                           "_ZN1AplERKS_",
                           "_ZNSt6vectorIiSaIiEE9push_backERKi",
                           "_Z1gPFvPA10_iE",
                           "_Z1hM1AFivE",
                           "_Z1hM1AKFivE",
                           "nonsense",
                           "_Z",
                           "_ZN1A"};
    for (auto n : names) {
        char *d = abi::__cxa_demangle(n, nullptr, nullptr, &st);
        P("%s = %s (%d)", n, d ? d : "-", st);
        free(d);
    }

    size_t n = 4;
    char *room = (char *)malloc(n);
    room = abi::__cxa_demangle("_Z18a_rather_long_namev", room, &n, &st);
    P("%s %d", room, n >= 21);
    free(room);
    P("end");
}
