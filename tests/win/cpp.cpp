#include <cstdio>
#include <stdexcept>
#include <string>

struct D {
    const char *n;

    ~D() {
        printf("cleanup %s\n", n);
    }
};

void f(int i) {
    D d{"inner"};
    if (i > 2)
        throw std::runtime_error("boom " + std::to_string(i));
    f(i + 1);
}

int main() {
    for (int k = 0; k < 2; k++)
        try {
            D d{"outer"};
            try {
                f(k);
            } catch (int) {}
        } catch (std::exception &e) {
            printf("caught %s\n", e.what());
        }
    try {
        try {
            throw 5;
        } catch (int x) {
            printf("re %d\n", x);
            throw;
        }
    } catch (int x) {
        printf("again %d\n", x);
    }
    return 9;
}
