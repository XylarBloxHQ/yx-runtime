#include "foundation.h"

typedef const void *R;

int SecItemAdd(R, R *);
int SecItemCopyMatching(R, R *);
int SecItemDelete(R);
int SecItemUpdate(R, R);
int SecRandomCopyBytes(R, unsigned long, void *);
R SecCopyErrorMessageString(int, void *);

extern R kSecClass;
extern R kSecClassGenericPassword;
extern R kSecAttrAccount;
extern R kSecAttrService;
extern R kSecValueData;
extern R kSecReturnData;
extern R kSecReturnAttributes;
extern R kSecMatchLimit;
extern R kSecMatchLimitOne;

char *getenv(const char *);

static NSMutableDictionary *q(NSString *a) {
    NSMutableDictionary *d = [NSMutableDictionary dictionary];
    [d setObject:(__bridge id)kSecClassGenericPassword forKey:(__bridge id)kSecClass];
    [d setObject:a forKey:(__bridge id)kSecAttrAccount];
    return d;
}

static NSData *val(const char *s) {
    return [NSData dataWithBytes:s length:strlen(s)];
}

static NSString *find(NSString *a, int *r) {
    NSMutableDictionary *d = q(a);
    [d setObject:[NSNumber numberWithBool:YES] forKey:(__bridge id)kSecReturnData];
    [d setObject:(__bridge id)kSecMatchLimitOne forKey:(__bridge id)kSecMatchLimit];
    R o = 0;
    *r = SecItemCopyMatching((__bridge R)d, &o);
    if (*r)
        return nil;
    NSData *x = (__bridge_transfer NSData *)o;
    return [[NSString alloc] initWithBytes:[x bytes] length:[x length] encoding:4];
}

int main(void) {
    @autoreleasepool {
        if (!getenv("KEYCHAIN_TEST")) {
            printf("run it with keychain.sh\n");
            return 1;
        }
        int r;
        OK(!find(@"k", &r) && r == -25300);
        OK(SecItemDelete((__bridge R)q(@"k")) == -25300);
        NSMutableDictionary *d = q(@"k");
        [d setObject:val("one") forKey:(__bridge id)kSecValueData];
        OK(!SecItemAdd((__bridge R)d, 0));
        OK(SecItemAdd((__bridge R)d, 0) == -25299);
        STR(find(@"k", &r), @"one");
        NSMutableDictionary *u = [NSMutableDictionary dictionary];
        [u setObject:val("two") forKey:(__bridge id)kSecValueData];
        OK(!SecItemUpdate((__bridge R)q(@"k"), (__bridge R)u));
        STR(find(@"k", &r), @"two");
        OK(SecItemUpdate((__bridge R)q(@"no"), (__bridge R)u) == -25300);
        OK(!SecItemDelete((__bridge R)q(@"k")));
        OK(!find(@"k", &r) && r == -25300);
        [d setObject:val("three") forKey:(__bridge id)kSecValueData];
        OK(!SecItemAdd((__bridge R)d, 0));
        STR(find(@"k", &r), @"three");
        OK(!SecItemDelete((__bridge R)q(@"k")));
        unsigned char a[16] = {0}, b[16] = {0};
        int same = 0;
        OK(!SecRandomCopyBytes(0, 16, a) && !SecRandomCopyBytes(0, 16, b));
        for (int i = 0; i < 16; i++)
            same += a[i] == b[i];
        OK(same < 8);
        OK(SecCopyErrorMessageString(-25300, 0) != 0);
        printf(bad ? "net3: %d wrong\n" : "net3: all right\n", bad);
        return bad != 0;
    }
}
