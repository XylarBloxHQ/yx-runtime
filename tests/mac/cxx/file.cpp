#include <cstdio>
#include <filesystem>
#include <fstream>
#include <algorithm>
#include <vector>
#include <string>
#include <set>
#include <chrono>

namespace fs = std::filesystem;

#define P(...) (printf(__VA_ARGS__), puts(""), fflush(stdout))

template <class F>

void fails(const char *w, F f) {
    try {
        f();
        P("%s fine", w);
    } catch (fs::filesystem_error &e) {
        std::string p = e.path1().filename().string(), q = e.path2().filename().string();
        P("%s %s [%s] [%s] %d", w,
          e.code() == std::errc::no_such_file_or_directory ? "missing"
          : e.code() == std::errc::file_exists             ? "exists"
          : e.code() == std::errc::directory_not_empty     ? "not empty"
          : e.code() == std::errc::not_a_directory         ? "no folder"
          : e.code() == std::errc::invalid_argument        ? "invalid"
                                                           : "other",
          p.c_str(), q.c_str(),
          std::string(e.what()).find("filesystem error") != std::string::npos);
    }
}

int main(int argc, char **argv) {
    for (const char *t :
         {"/a/b.txt", "a/b/", "/", "", ".", "..", "a//b///c", "/a/../b/./c", ".hidden", "x.tar.gz",
          "a/.", "dir/..", "//net/x", "a.", "../../a", "/..", "a/b/../..", "./a"}) {
        fs::path p(t);
        std::string parts;
        for (auto x : p)
            parts += x.string() + "|";
        P("[%s] root %s%s%s rel %s dir %s file %s stem %s ext %s norm %s abs %d parts %s", t,
          p.root_name().c_str(), p.root_directory().c_str(), p.root_path().c_str(),
          p.relative_path().c_str(), p.parent_path().c_str(), p.filename().c_str(),
          p.stem().c_str(), p.extension().c_str(), p.lexically_normal().c_str(), p.is_absolute(),
          parts.c_str());
    }

    {
        fs::path a = "a/b";
        P("%s %s %s %s", (a / "c").c_str(), (a / "/c").c_str(),
          fs::path("/x/y/z").lexically_relative("/x/q").c_str(),
          fs::path("a").lexically_proximate("b").c_str());
        a.replace_extension("txt");
        a.replace_filename("n.dat");
        P("%s", a.c_str());
        a.remove_filename();
        P("%s %d", a.c_str(), a.has_filename());
        P("%d %d %d", fs::path("a/b") < fs::path("a/c"), fs::path("a//b") == fs::path("a/b"),
          fs::hash_value(fs::path("a//b")) == fs::hash_value(fs::path("a/b")));
        a += "plus";
        P("%s %d", a.c_str(), (int)fs::path("/a/b").compare("/a") > 0);
        auto it = fs::path("/a/b/c").end();
        --it;
        --it;
        fs::path last = *it;
        P("%s", last.c_str());
    }

    fs::path d = argv[1];
    P("%d", fs::create_directories(d / "one/two/three"));
    P("%d %d", fs::create_directories(d / "one"), fs::create_directory(d / "one"));
    {
        std::ofstream o(d / "one/file.txt");
        o << "hello " << 42 << "\nsecond\n";
        P("%d %d", o.good(), o.is_open());
    }

    {
        std::ifstream i(d / "one/file.txt");
        std::string a;
        int n;
        i >> a >> n;
        P("%s %d", a.c_str(), n);
        i.seekg(0, std::ios::end);
        P("size %d", (int)i.tellg());
        i.seekg(0);
        std::getline(i, a);
        std::getline(i, a);
        P("%s", a.c_str());
        std::fstream b(d / "one/file.txt", std::ios::in | std::ios::out | std::ios::binary);
        b.seekp(6);
        b << "XY";
        b.seekg(0);
        std::getline(b, a);
        P("%s", a.c_str());
        std::ifstream none(d / "none");
        P("%d", none.fail());
        std::ofstream app(d / "one/file.txt", std::ios::app);
        app << std::string(9000, 'z');
    }

    P("%d %d %d %d", (int)fs::file_size(d / "one/file.txt"), fs::exists(d / "one"),
      fs::is_directory(d / "one"), fs::is_regular_file(d / "one"));
    fs::copy_file(d / "one/file.txt", d / "copy");
    P("copy %d", (int)fs::file_size(d / "copy"));
    fails("copy again", [&] { fs::copy_file(d / "one/file.txt", d / "copy"); });
    P("%d %d", fs::copy_file(d / "one/file.txt", d / "copy", fs::copy_options::skip_existing),
      fs::copy_file(d / "one/file.txt", d / "copy", fs::copy_options::overwrite_existing));
    fs::resize_file(d / "copy", 10);
    P("%d", (int)fs::file_size(d / "copy"));
    fs::rename(d / "copy", d / "moved");
    P("%d %d", fs::exists(d / "copy"), fs::exists(d / "moved"));
    fs::create_symlink("moved", d / "link");
    P("%d %s %d %d", fs::is_symlink(d / "link"), fs::read_symlink(d / "link").c_str(),
      (int)fs::file_size(d / "link"), fs::equivalent(d / "link", d / "moved"));
    fs::create_hard_link(d / "moved", d / "hard");
    P("links %d", (int)fs::hard_link_count(d / "hard"));
    fs::permissions(d / "hard", fs::perms::owner_write, fs::perm_options::remove);
    P("perms %o", (unsigned)fs::status(d / "moved").permissions() & 0700);
    fs::permissions(d / "hard", fs::perms(0600));
    P("canonical %d %s", fs::canonical(d / "one/../link") == fs::canonical(d) / "moved",
      fs::weakly_canonical(d / "nope/../x").filename().c_str());
    {
        std::set<std::string> s;
        for (auto &e : fs::directory_iterator(d))
            s.insert(e.path().filename().string() +
                     (e.is_directory() ? "/"
                      : e.is_symlink() ? "@"
                                       : "") +
                     std::to_string(e.is_regular_file() ? e.file_size() : 0));
        std::string o;
        for (auto &x : s)
            o += x + " ";
        P("%s", o.c_str());
        s.clear();
        fs::create_directory(d / "one/skip");
        std::ofstream(d / "one/skip/deep") << 1;
        for (auto i = fs::recursive_directory_iterator(d); i != fs::recursive_directory_iterator();
             ++i) {
            if (i->path().filename() == "skip")
                i.disable_recursion_pending();
            s.insert(std::to_string(i.depth()) + i->path().filename().string());
        }

        o = "";
        for (auto &x : s)
            o += x + " ";
        P("%s", o.c_str());
    }

    {
        fs::directory_entry x(d / "link"), n(d / "nope");
        P("%d %d %d %d %d", x.exists(), x.is_symlink(), (int)x.file_size(),
          x.last_write_time() == fs::last_write_time(d / "moved"), n.exists());
        x.assign(d / "one");
        P("%d %o", x.is_directory(), (unsigned)x.symlink_status().permissions() & 0700);
    }

    {
        auto t = fs::file_time_type::clock::now();
        auto w = fs::last_write_time(d / "moved");
        P("%d", t - w < std::chrono::seconds(10) && t >= w);
        fs::last_write_time(d / "moved", w - std::chrono::hours(5));
        P("%d", (int)std::chrono::duration_cast<std::chrono::minutes>(
                    w - fs::last_write_time(d / "moved"))
                    .count());
        auto s = fs::space(d);
        P("%d", s.capacity > 0 && s.free >= s.available);
        auto old = fs::current_path();
        fs::current_path(d);
        P("%d %d", fs::equivalent(".", d), fs::absolute("x") == fs::current_path() / "x");
        fs::current_path(old);
        P("%d", fs::is_directory(fs::temp_directory_path()));
        P("%d %d", fs::is_empty(d / "one/two/three"), fs::is_empty(d));
    }

    fails("size", [&] { (void)fs::file_size(d / "nope"); });
    fails("remove", [&] { fs::remove(d / "one"); });
    fails("rename", [&] { fs::rename(d / "nope", d / "x"); });
    fails("iterate", [&] { fs::directory_iterator i(d / "nope"); });
    fails("canonical", [&] { (void)fs::canonical(d / "nope/x"); });
    fails("status",
          [&] { P("%d", (int)fs::status(d / "nope").type() == (int)fs::file_type::not_found); });
    std::error_code e;
    (void)fs::file_size(d / "nope", e);
    P("%d %s", !!e, e.category().name());
    P("%d", fs::remove(d / "nope"));
    fs::copy(d / "one", d / "tree", fs::copy_options::recursive);
    P("%d %d", fs::exists(d / "tree/skip/deep"), fs::exists(d / "tree/two/three"));
    P("removed %d", (int)fs::remove_all(d));
    P("%d", fs::exists(d));
    P("end");
}
