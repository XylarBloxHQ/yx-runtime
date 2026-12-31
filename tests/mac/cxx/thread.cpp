#include <cstdio>
#include <cstdlib>
#include <ctime>
#include <thread>
#include <mutex>
#include <shared_mutex>
#include <condition_variable>
#include <future>
#include <memory>
#include <atomic>
#include <vector>
#include <deque>
#include <chrono>
#include <string>
#include <stdexcept>
#include <system_error>

#define P(...) (printf(__VA_ARGS__), puts(""))

using namespace std::chrono;

struct Q {
    std::mutex m;
    std::condition_variable c, d;
    std::deque<int> q;

    void put(int v) {
        std::unique_lock<std::mutex> l(m);
        d.wait(l, [&] { return q.size() < 8; });
        q.push_back(v);
        c.notify_one();
    }

    int take() {
        std::unique_lock<std::mutex> l(m);
        c.wait(l, [&] { return !q.empty(); });
        int v = q.front();
        q.pop_front();
        d.notify_one();
        return v;
    }
};

struct Node : std::enable_shared_from_this<Node> {
    static std::atomic<int> alive;
    std::shared_ptr<Node> next;
    int v;

    Node(int v) : v(v) {
        alive++;
    }

    virtual ~Node() {
        alive--;
    }
};

std::atomic<int> Node::alive;

struct Kid : Node {
    using Node::Node;
};

struct Slow {
    int v;

    Slow() {
        std::this_thread::sleep_for(milliseconds(20));
        v = 5;
        made++;
    }

    static std::atomic<int> made;
};

std::atomic<int> Slow::made;

Slow &slow() {
    static Slow s;
    return s;
}

struct Local {
    std::string s = "a thread's own string, too long for the short form";
    static std::atomic<int> gone;

    ~Local() {
        gone++;
    }
};

std::atomic<int> Local::gone;
thread_local Local local;

template <class F>

void err(const char *w, F f) {
    try {
        f();
        P("%s fine", w);
    } catch (std::system_error &e) {
        P("%s system_error %d", w,
          e.code() == std::errc::operation_not_permitted         ? 1
          : e.code() == std::errc::resource_deadlock_would_occur ? 2
          : e.code() == std::errc::invalid_argument              ? 3
                                                                 : e.code().value());
    } catch (std::future_error &e) {
        P("%s future_error %d", w,
          e.code() == std::future_errc::broken_promise              ? 1
          : e.code() == std::future_errc::promise_already_satisfied ? 2
          : e.code() == std::future_errc::no_state                  ? 3
                                                                    : 4);
    } catch (std::exception &e) {
        P("%s %s", w, e.what());
    }
}

int main(int argc, char **) {
    if (argc > 1) {
        std::thread t([] { throw std::runtime_error("in a thread"); });
        t.join();
    }
    {
        std::vector<std::thread> v;
        long n = 0;
        std::atomic<long> a{0};
        std::mutex m;
        for (int i = 0; i < 8; i++)
            v.emplace_back([&, i] {
                for (int k = 0; k < 20000; k++) {
                    std::lock_guard<std::mutex> l(m);
                    n += i;
                    a++;
                }
            });
        for (auto &t : v)
            t.join();
        P("mutex %ld %ld", n, a.load());
    }

    {
        Q q;
        long s = 0;
        std::thread a([&] {
            for (int i = 0; i < 20000; i++)
                q.put(i);
        }),
            b([&] {
                for (int i = 0; i < 20000; i++)
                    s += q.take();
            });
        a.join();
        b.join();
        P("queue %ld", s);
    }

    {
        std::shared_mutex m;
        long n = 0;
        std::atomic<int> torn{0};
        long x = 0, y = 0;
        std::vector<std::thread> v;
        for (int i = 0; i < 3; i++)
            v.emplace_back([&] {
                for (int k = 0; k < 5000; k++) {
                    std::unique_lock<std::shared_mutex> l(m);
                    x++;
                    y++;
                }
            });
        for (int i = 0; i < 3; i++)
            v.emplace_back([&] {
                for (int k = 0; k < 5000; k++) {
                    std::shared_lock<std::shared_mutex> l(m);
                    if (x != y)
                        torn++;
                }
            });
        for (auto &t : v)
            t.join();
        P("shared %ld %d", x, torn.load());
        m.lock_shared();
        P("try %d %d", m.try_lock(), std::async(std::launch::async, [&] {
                                         bool r = m.try_lock_shared();
                                         if (r)
                                             m.unlock_shared();
                                         return r;
                                     }).get());
        m.unlock_shared();
    }

    {
        std::recursive_mutex m;
        m.lock();
        m.lock();
        P("recursive %d %d", m.try_lock(),
          std::async(std::launch::async, [&] { return m.try_lock(); }).get());
        m.unlock();
        m.unlock();
        m.unlock();
    }

    {
        std::mutex m;
        std::condition_variable c;
        std::unique_lock<std::mutex> l(m);
        auto a = steady_clock::now();
        auto r = c.wait_for(l, milliseconds(25));
        auto d = steady_clock::now() - a;
        P("wait_for %d %d", r == std::cv_status::timeout,
          d >= milliseconds(25) && d < milliseconds(400));
        r = c.wait_until(l, system_clock::now() - seconds(1));
        P("past %d", r == std::cv_status::timeout);
        std::condition_variable_any ca;
        std::recursive_mutex rm;
        std::unique_lock<std::recursive_mutex> rl(rm);
        P("any %d", ca.wait_for(rl, milliseconds(5)) == std::cv_status::timeout);
    }

    {
        std::promise<int> p;
        auto f = p.get_future();
        std::thread t([&] {
            std::this_thread::sleep_for(milliseconds(10));
            p.set_value(9);
        });
        P("future %d", f.get());
        t.join();
        std::promise<void> v;
        auto vf = v.get_future().share();
        auto vg = vf;
        std::thread u([&] { v.set_value(); });
        vf.get();
        vg.get();
        u.join();
        P("void ready");
        auto a = std::async(std::launch::async, [] {
            throw std::logic_error("from async");
            return 1;
        });
        err("async", [&] { a.get(); });
        auto d = std::async(std::launch::deferred, [] { return 3; });
        bool def = d.wait_for(seconds(0)) == std::future_status::deferred;
        P("deferred %d %d", def, d.get());
        err("broken", [] {
            std::future<int> f;
            {
                std::promise<int> p;
                f = p.get_future();
            }

            f.get();
        });

        err("twice", [] {
            std::promise<int> p;
            p.set_value(1);
            p.set_value(2);
        });

        err("twice void", [] {
            std::promise<void> p;
            p.set_value();
            p.set_value();
        });

        err("no state", [] {
            std::promise<int> p, q = std::move(p);
            p.get_future();
        });
        err("retrieved", [] {
            std::promise<int> p;
            p.get_future();
            p.get_future();
        });

        std::packaged_task<int(int)> k([](int x) { return x * 2; });
        auto kf = k.get_future();
        std::thread(std::move(k), 21).join();
        P("task %d", kf.get());
        std::promise<int> w;
        auto wf = w.get_future();
        P("not yet %d", wf.wait_for(milliseconds(5)) == std::future_status::timeout);
        w.set_exception(std::make_exception_ptr(std::out_of_range("set")));
        err("set", [&] { wf.get(); });
        std::promise<std::string> e;
        auto ef = e.get_future();
        std::thread([&] { e.set_value_at_thread_exit(std::string(40, 'e')); }).join();
        P("at exit %s", ef.get().c_str());
        std::promise<void> ve;
        auto vef = ve.get_future();
        std::thread([&] { ve.set_value_at_thread_exit(); }).join();
        vef.get();
        std::condition_variable nc;
        std::mutex nm;
        bool done = false;
        {
            std::unique_lock<std::mutex> l(nm);
            std::thread([&] {
                std::unique_lock<std::mutex> l(nm);
                done = true;
                std::notify_all_at_thread_exit(nc, std::move(l));
            }).detach();
            nc.wait(l, [&] { return done; });
            P("notified");
        }
    }

    err("join", [] {
        std::thread t;
        t.join();
    });
    err("detach", [] {
        std::thread t;
        t.detach();
    });
    err("unlock", [] {
        std::mutex m;
        std::unique_lock<std::mutex> l(m, std::defer_lock);
        l.unlock();
    });

    err("lock twice", [] {
        std::mutex m;
        std::unique_lock<std::mutex> l(m);
        l.lock();
    });

    {
        std::vector<std::thread> v;
        std::atomic<int> sum{0};
        for (int i = 0; i < 6; i++)
            v.emplace_back([&] { sum += slow().v; });
        for (auto &t : v)
            t.join();
        P("static %d %d", sum.load(), Slow::made.load());
        std::once_flag f;
        int n = 0;
        std::atomic<int> tries{0};
        v.clear();
        for (int i = 0; i < 6; i++)
            v.emplace_back([&] {
                try {
                    std::call_once(f, [&] {
                        if (tries++ < 2)
                            throw 1;
                        n++;
                    });
                } catch (int) {}
            });
        for (auto &t : v)
            t.join();
        P("once %d %d", n, tries.load());
    }

    {
        std::vector<std::thread> v;
        for (int i = 0; i < 5; i++)
            v.emplace_back([] { local.s += "x"; });
        for (auto &t : v)
            t.join();
        P("thread_local %d", Local::gone.load());
    }

    {
        std::shared_ptr<Node> p = std::make_shared<Kid>(1);
        std::weak_ptr<Node> w = p;
        auto q = p->shared_from_this();
        bool kid = std::dynamic_pointer_cast<Kid>(p) != nullptr;
        P("count %ld %ld %d", p.use_count(), w.use_count(), kid);
        std::vector<std::thread> v;
        for (int i = 0; i < 6; i++)
            v.emplace_back([w] {
                for (int k = 0; k < 20000; k++)
                    if (auto s = w.lock()) {
                        auto t = s;
                        t->v;
                    }
            });
        for (auto &t : v)
            t.join();
        P("count %ld", p.use_count());
        p.reset();
        q.reset();
        P("gone %d %d", w.expired(), Node::alive.load());
        std::shared_ptr<Node> head;
        for (int i = 0; i < 1000; i++) {
            auto n = std::shared_ptr<Node>(new Node(i));
            n->next = head;
            head = n;
        }

        P("alive %d", Node::alive.load());
        head.reset();
        P("alive %d", Node::alive.load());
        int del = 0;
        {
            std::shared_ptr<int> s(new int(4), [&](int *x) {
                del++;
                delete x;
            });
            P("deleter %d", std::get_deleter<int>(s) == nullptr);
            std::shared_ptr<void> o = s;
        }

        P("deleted %d", del);
    }

    {
        std::shared_ptr<int> g = std::make_shared<int>(0);
        std::vector<std::thread> v;
        for (int i = 0; i < 4; i++)
            v.emplace_back([&] {
                for (int k = 0; k < 5000; k++) {
                    auto o = std::atomic_load(&g);
                    while (!std::atomic_compare_exchange_weak(&g, &o,
                                                              std::make_shared<int>(*o + 1))) {}
                }
            });
        for (auto &t : v)
            t.join();
        P("atomic shared_ptr %d", *g);
    }

    {
        auto a = system_clock::now();
        auto b = steady_clock::now();
        time_t t = time(nullptr);
        std::this_thread::sleep_for(microseconds(1500));
        std::this_thread::sleep_until(steady_clock::now() + milliseconds(2));
        auto d = steady_clock::now() - b;
        P("clock %d %d %d", std::abs(system_clock::to_time_t(a) - t) <= 1, d >= microseconds(3500),
          d < milliseconds(300));
        P("cores %d", std::thread::hardware_concurrency() > 0);
        std::thread x([] {}), y;
        P("ids %d %d", x.get_id() != std::this_thread::get_id(), y.get_id() == std::thread::id());
        y = std::move(x);
        y.join();
    }

    P("end");
}
