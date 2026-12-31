#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>

static int cmp(const void *a, const void *b) {
    return *(int *)a - *(int *)b;
}

static __thread int tls = 7;
static CRITICAL_SECTION cs;
static int total;

static DWORD WINAPI worker(void *p) {
    tls += (int)(INT_PTR)p;
    for (int i = 0; i < 10000; i++) {
        EnterCriticalSection(&cs);
        total++;
        LeaveCriticalSection(&cs);
    }

    return tls;
}

int main(int argc, char **argv) {
    printf("args %d %s\n", argc, argc > 1 ? argv[1] : "-");
    int v[] = {5, 3, 9, 1};
    qsort(v, 4, sizeof(int), cmp);
    printf("sorted %d %d %d %d | %5.2f|%-6s|%06x|%lld|%e|%g\n", v[0], v[1], v[2], v[3],
           sqrt(2.0) * 10, "ab", 0xbeef, 1234567890123LL, 12345.678, 0.0001);
    char *m = malloc(100000);
    memset(m, 'x', 99999);
    m[99999] = 0;
    m = realloc(m, 200000);
    printf("heap %zu\n", strlen(m));
    free(m);
    InitializeCriticalSection(&cs);
    HANDLE t[4];
    for (int i = 0; i < 4; i++)
        t[i] = CreateThread(0, 0, worker, (void *)(INT_PTR)(i + 1), 0, 0);
    WaitForMultipleObjects(4, t, TRUE, INFINITE);
    DWORD code;
    GetExitCodeThread(t[3], &code);
    printf("threads total %d exit %lu tls %d\n", total, code, tls);
    FILE *f = fopen("yx_test.txt", "w");
    fprintf(f, "line %d\n", 42);
    fclose(f);
    char buf[64] = {0};
    f = fopen("yx_test.txt", "r");
    fgets(buf, 64, f);
    fclose(f);
    printf("file %s", buf);
    remove("yx_test.txt");
    HANDLE ev = CreateEventA(0, FALSE, FALSE, 0);
    printf("timeout %d\n", WaitForSingleObject(ev, 20) == WAIT_TIMEOUT);
    SetEvent(ev);
    printf("event %d\n", WaitForSingleObject(ev, 20) == WAIT_OBJECT_0);
    LARGE_INTEGER a, b, q;
    QueryPerformanceFrequency(&q);
    QueryPerformanceCounter(&a);
    Sleep(30);
    QueryPerformanceCounter(&b);
    double ms = (b.QuadPart - a.QuadPart) * 1000.0 / q.QuadPart;
    printf("sleep ok %d\n", ms >= 29 && ms < 60);
    int x = 0;
    sscanf("77 abc", "%d", &x);
    printf("scan %d atoi %d\n", x, atoi("123"));
    return 5;
}
