#include "appkit.h"
#include "far.h"

dispatch_queue_t dispatch_get_global_queue(long, unsigned long);

typedef struct tm tm;

struct timeval {
    long seconds;
    int microseconds;
};

int gettimeofday(struct timeval *, void *);
tm *gmtime(const long *);
size_t strftime(char *, size_t, const char *, const tm *);
char *strstr(const char *, const char *);
char *strchr(const char *, int);
int strncmp(const char *, const char *, size_t);
int atexit(void (*)(void));

@interface NSURL : NSObject
- (NSString *)absoluteString;
@end

@interface D : NSObject
@end

static char **servers;
static int count, place, app_log, deaf;
static double begun;

double CACurrentMediaTime(void);

static void log_line(const char *text) {
    char stamp[40], line[600];
    struct timeval now;
    gettimeofday(&now, 0);
    strftime(stamp, 40, "%Y-%m-%dT%H:%M:%S", gmtime(&now.seconds));
    int length = snprintf(line, 600, "%s.%03dZ,1.0,3f,6 %s\n", stamp,
                          now.microseconds / 1000, text);
    write(app_log, line, length);
}

static void join(const char *name, const char *how) {
    size_t length = strlen(name);
    for (int k = 0; k < count; k++) {
        if (strncmp(servers[k], name, length) || servers[k][length] != '=')
            continue;
        char text[400];
        snprintf(text, 400, "[FLog::GameJoinUtil] GameJoinUtil::%s: URL: x", how);
        log_line(text);
        snprintf(text, 400, "[FLog::Output] ! Joining game '%s' place %d at 127.0.0.1", name,
                 place);
        log_line(text);
        int port = atoi(servers[k] + length + 1);
        int location = atoi(strchr(servers[k], '@') + 1);
        dispatch_async(dispatch_get_global_queue(0, 0), ^{ game(port | location << 16, 0, 260); });
    }
}

@implementation D

- (void)application:(id)a openURLs:(NSArray *)l {
    const char *link = [[(NSURL *)[l objectAtIndex:0] absoluteString] UTF8String];
    printf("after %.0f ms link %s\n", (CACurrentMediaTime() - begun) * 1e3, link);
    fflush(0);
    char *server = strstr(link, "gameInstanceId=");
    if (server && !deaf)
        join(server + 15, "joinGamePostGameInstance");
}

@end

int main(int c, char **v) {
    static D *d;
    d = [D new];
    [[NSApplication sharedApplication] setDelegate:d];
    app_log = open(v[1], 0x209, 0644);
    place = atoi(v[2]);
    deaf = !strcmp(v[3], "deaf");
    double seconds = atoi(v[4]);
    servers = v + 6;
    count = c - 6;
    for (int i = 0; i < 9; i++)
        ask(3478 | (i % 3 + 1) << 16, 1);
    begun = CACurrentMediaTime();
    join("start", v[5]);
    dispatch_after(dispatch_time(0, seconds * 1e9), &_dispatch_main_q, ^{ exit(0); });
    [NSApp run];
}
