#include <cstdio>
#include <string>
#include <vector>
#include <stdexcept>
#include <algorithm>
#include <random>
#include <climits>
#include <cstring>
#include <cfloat>
#include <cmath>
#include <list>
#include <iterator>

#define P(...) (printf(__VA_ARGS__), puts(""))

template <class S>

void show(const char *what, const S &s) {
    unsigned h = 5381;
    for (auto c : s)
        h = h * 33 + (unsigned)c;
    printf("%s %zu %08x ", what, s.size(), h);
    for (size_t i = 0; i < std::min<size_t>(s.size(), 40); i++)
        putchar((int)s[i]);
    puts(s.c_str()[s.size()] == 0 && s.capacity() >= s.size() ? "" : " BAD");
}

template <class T>

struct Forward {
    const T *p;
    typedef std::forward_iterator_tag iterator_category;
    typedef T value_type;
    typedef ptrdiff_t difference_type;
    typedef const T *pointer;
    typedef const T &reference;

    const T &operator*() const {
        return *p;
    }

    Forward &operator++() {
        ++p;
        return *this;
    }

    Forward operator++(int) {
        auto o = *this;
        ++p;
        return o;
    }

    bool operator==(Forward o) const {
        return p == o.p;
    }

    bool operator!=(Forward o) const {
        return p != o.p;
    }
};

template <class F>

void fails(const char *what, F f) {
    try {
        f();
        P("%s fine", what);
    } catch (std::out_of_range &) {
        P("%s out_of_range", what);
    } catch (std::length_error &) {
        P("%s length_error", what);
    } catch (std::invalid_argument &) {
        P("%s invalid_argument", what);
    }
}

template <class C>

void all(const C *lorem) {
    typedef std::basic_string<C> S;
    const S l(lorem);
    show("copy", l);
    S s(l, 6);
    show("from 6", s);
    s = S(l, 3, 9);
    show("part", s);
    s.assign(5, 'x');
    show("assign n c", s);
    s.assign(50, 'y');
    show("assign 50", s);
    s.assign(lorem, 7);
    show("assign p n", s);
    s.assign(lorem);
    show("assign p", s);
    s.assign(l, 2, 30);
    show("assign part", s);
    s = l;
    show("=", s);
    s = lorem;
    show("= p", s);
    s = 'q';
    show("= c", s);
    s.append(l);
    show("append", s);
    s.append(l, 4, 5);
    show("append part", s);
    s.append(lorem, 3);
    show("append p n", s);
    s.append(lorem);
    show("append p", s);
    s.append(3, 'z');
    show("append n c", s);
    s += 'w';
    s += s;
    show("append self", s);
    s.append(s.data() + 3, 20);
    show("append inside", s);
    s = l;
    s.insert(3, l);
    show("insert", s);
    s.insert(1, lorem);
    show("insert p", s);
    s.insert(2, lorem, 4);
    show("insert p n", s);
    s.insert(0, 3, '-');
    show("insert n c", s);
    s.insert(5, l, 2, 6);
    show("insert part", s);
    s.insert(4, s.data() + 2, 10);
    show("insert inside", s);
    s.insert(s.begin() + 4, '!');
    show("insert it c", s);
    s.insert(s.end(), '?');
    show("insert end", s);
    s.insert(s.begin(), 4, '+');
    show("insert it n c", s);
    std::list<C> li(lorem, lorem + 9);
    s.insert(s.begin() + 2, li.begin(), li.end());
    show("insert range", s);
    s.insert(s.begin() + 1, Forward<C>{lorem}, Forward<C>{lorem + 30});
    show("insert forward", s);
    s.erase(2, 7);
    show("erase", s);
    s.erase(s.begin());
    show("erase it", s);
    s.erase(s.begin() + 1, s.begin() + 10);
    show("erase range", s);
    s.erase(20);
    show("erase tail", s);
    s.pop_back();
    show("pop", s);
    s.replace(2, 3, l);
    show("replace", s);
    s.replace(2, 30, lorem, 5);
    show("replace p n", s);
    s.replace(1, 4, lorem);
    show("replace p", s);
    s.replace(1, 4, 9, '#');
    show("replace n c", s);
    s.replace(1, 9, 2, '#');
    show("replace shorter", s);
    s.replace(3, 4, l, 1, 6);
    show("replace part", s);
    s.replace(2, 2, s.data() + 4, 6);
    show("replace inside", s);
    s.replace(s.begin(), s.begin() + 2, l);
    show("replace it", s);
    s.resize(12);
    show("resize", s);
    s.resize(70, '.');
    show("resize up", s);
    s.reserve(500);
    P("%d", s.capacity() >= 500);
    show("reserve", s);
    s.shrink_to_fit();
    P("%d", s.capacity() < 100);
    show("shrink", s);
    s.resize(4);
    s.shrink_to_fit();
    P("%d", s.capacity() < 30);
    show("short again", s);
    S t(l);
    s.swap(t);
    show("swap", s);
    show("swapped", t);
    S m(std::move(s));
    show("moved", m);
    s = std::move(m);
    show("moved back", s);
    s.clear();
    show("clear", s);
    s.push_back('a');
    for (int i = 0; i < 100; i++)
        s.push_back('b' + i % 20);
    show("push", s);
    s = l;
    C one[] = {'o', 0}, no[] = {'?', '!', 0}, vowels[] = {'a', 'e', 'i', 'o', 'u', 0};
    P("find %zd %zd %zd %zd %zd %zd", s.find('o'), s.find('o', 20), s.find(lorem + 6),
      s.find(lorem + 6, 7), s.find(no), s.find(S()));
    P("rfind %zd %zd %zd %zd %zd %zd", s.rfind('o'), s.rfind('o', 10), s.rfind(lorem + 6),
      s.rfind(one, 5), s.rfind(no), s.rfind(S()));
    P("of %zd %zd %zd %zd %zd %zd", s.find_first_of(vowels), s.find_first_of(vowels, 5, 2),
      s.find_last_of(vowels), s.find_last_of(vowels, 8), s.find_first_of(no), s.find_last_of('L'));
    P("not %zd %zd %zd %zd", s.find_first_not_of(lorem), s.find_first_not_of(vowels, 1),
      s.find_last_not_of(vowels), s.find_last_not_of(lorem));
    auto sg = [](int x) {
        return (x > 0) - (x < 0);
    };
    P("compare %d %d %d %d %d %d %d", sg(s.compare(l)), sg(s.compare(lorem + 1)),
      sg(s.compare(0, 5, l)), sg(s.compare(0, 5, lorem, 5)), sg(s.compare(2, 4, l, 2, 4)),
      sg(s.compare(1, 3, lorem)), sg(S().compare(one)));
    C buf[20];
    size_t did = s.copy(buf, 10, 6);
    P("copy %zd %d", did, (int)buf[9]);
    P("ops %d %d %d", s == l, s < l, s != lorem);
    show("plus", lorem + S(one));
    show("plus2", S(one) + lorem + C('c') + S(l));
    show("substr", s.substr(3, 8));
    P("%d %d", (int)s.at(4), (int)s.back());
    fails("at", [&] { s.at(s.size()); });
    fails("substr", [&] { s.substr(s.size() + 1); });
    fails("substr end", [&] { s.substr(s.size()); });
    fails("insert", [&] { s.insert(1000, lorem); });
    fails("erase", [&] { s.erase(1000); });
    fails("replace", [&] { s.replace(1000, 1, lorem); });
    fails("compare", [&] { s.compare(1000, 1, l); });
    fails("append", [&] { s.append(l, 1000, 1); });
    fails("resize", [&] { s.resize(~size_t(0) - 5); });
    fails("reserve", [&] { s.reserve(~size_t(0) - 5); });
    fails("construct", [&] { S(~size_t(0) - 7, 'a'); });
    fails("part", [&] { S(l, 1000); });
    show("unchanged", s);

    std::mt19937 r(7);
    S a;
    std::vector<C> v;
    int wrong = 0;
    for (int i = 0; i < 40000; i++) {
        size_t p = v.empty() ? 0 : r() % (v.size() + 1), n = r() % 30,
               k = std::min(n, v.size() - p);
        C c = 'a' + r() % 26;
        switch (r() % 9) {
        case 0:
            a.insert(p, n, c);
            v.insert(v.begin() + p, n, c);
            break;
        case 1:
            a.erase(p, n);
            v.erase(v.begin() + p, v.begin() + p + k);
            break;
        case 2:
            a.replace(p, n, lorem, n);
            v.erase(v.begin() + p, v.begin() + p + k);
            v.insert(v.begin() + p, lorem, lorem + n);
            break;
        case 3:
            a.push_back(c);
            v.push_back(c);
            break;
        case 4:
            a.append(lorem, n);
            v.insert(v.end(), lorem, lorem + n);
            break;
        case 5:
            if (v.size() > 200) {
                a.resize(n);
                v.resize(n);
                a.shrink_to_fit();
            }

            break;
        case 6:
            a.insert(p, lorem, n);
            v.insert(v.begin() + p, lorem, lorem + n);
            break;
        case 7: {
            S b(a);
            a = b;
            a.reserve(r() % 300);
        } break;
        case 8:
            if (!v.empty()) {
                a.pop_back();
                v.pop_back();
            }
        }

        if (a.size() != v.size() || !std::equal(v.begin(), v.end(), a.begin()) ||
            a.c_str()[a.size()])
            wrong++;
    }

    P("random %d %zu", wrong, a.size());
}

int main() {
    puts("char");
    all<char>("Lorem ipsum dolor sit amet, consectetur adipiscing elit");
    puts("wchar_t");
    all<wchar_t>(L"Lorem ipsum dolor sit amet, consectetur adipiscing elit");
    for (long long x : {0LL, -1LL, 9LL, 10LL, 99LL, 100LL, 12345LL, -99999LL, (long long)INT_MAX,
                        (long long)INT_MIN, LLONG_MAX, LLONG_MIN})
        P("%s %s %s %s %s %s %ls", std::to_string((int)x).c_str(),
          std::to_string((unsigned)x).c_str(), std::to_string((long)x).c_str(),
          std::to_string((unsigned long)x).c_str(), std::to_string(x).c_str(),
          std::to_string((unsigned long long)x).c_str(), std::to_wstring(x).c_str());
    for (const char *t : {"42", "  -17xyz", "+5", "0x1F", "077", "", "zz", "99999999999",
                          "-99999999999", "99999999999999999999", "-", " ", "1e5", "zz9"}) {
        std::wstring w(t, t + strlen(t));
        for (int b : {10, 16, 0, 36, 8}) {
            size_t at = 77;
            fails(t, [&] {
                int v = std::stoi(t, &at, b);
                P("stoi %d %zu", v, at);
            });
            fails(t, [&] { P("stol %ld", std::stol(w, &at, b)); });
            fails(t, [&] { P("stoul %lu", std::stoul(t, &at, b)); });
            fails(t, [&] {
                auto v = std::stoull(w, &at, b);
                P("stoull %llu %zu", v, at);
            });
            fails(t, [&] { P("stoll %lld", std::stoll(t, nullptr, b)); });
        }
    }

    for (const char *t :
         {"3.25", " -1e10xyz", "0x1.8p3", "inf", "-NAN", "nan(12)z", "1e999", "1e-999", "", ".",
          ".5.", "1e", "1e+", "infinit", "123456789012345678901234567890", "0.1", "+7"}) {
        std::wstring w(t, t + strlen(t));
        size_t at = 77;
        fails(t, [&] {
            double v = std::stod(t, &at);
            P("stod %.17g %zu", v, at);
        });
        fails(t, [&] { P("stof %.9g", std::stof(w, &at)); });
    }
}
