#include "foundation.h"

static int freed;

@interface Thing : NSObject <NSCopying> {
@public
    int n;
}
@end

@implementation Thing

- (void)dealloc {
    freed++;
}

- (BOOL)isEqual:(id)o {
    return [o isKindOfClass:[Thing class]] && ((Thing *)o)->n == n;
}

- (NSUInteger)hash {
    return n & 7;
}

- (id)copyWithZone:(NSZone *)z {
    return self;
}

- (NSString *)description {
    return [NSString stringWithFormat:@"thing %d", n];
}

@end

static Thing *thing(int n) {
    Thing *t = [Thing new];
    t->n = n;
    return t;
}

@interface Own : NSString
@end

@implementation Own

- (NSUInteger)length {
    return 3;
}

- (unichar)characterAtIndex:(NSUInteger)i {
    return 'a' + i;
}

@end

static NSString *forward(NSString *f, ...) {
    __builtin_va_list a;
    __builtin_va_start(a, f);
    NSString *s = [[NSString alloc] initWithFormat:f arguments:a];
    __builtin_va_end(a);
    return s;
}

static void strings(void) {
    NSString *e = @"a😀é";
    OK([e length] == 4 && [e characterAtIndex:1] == 0xd83d);
    OK(!strcmp([e UTF8String], "a😀é"));
    OK([[NSString stringWithUTF8String:"a😀é"] isEqual:e] &&
       [[NSString stringWithUTF8String:"a😀é"] hash] == [e hash]);
    OK([NSString stringWithUTF8String:"\xff\xfe"] == nil);
    STR(([NSString stringWithFormat:@"%@ %d %s %.2f %lu %C|%5d|%-5d|%05d|%x|%%|%c", @"x😀", -5,
                                    "né", 3.14159, 1234567890123UL, (unichar)0x20ac, 42, 42, 42,
                                    255, 'q']),
        @"x😀 -5 né 3.14 1234567890123 €|   42|42   |00042|ff|%|q");
    STR(([NSString stringWithFormat:@"%2$@ %1$@ %3$d %2$@", @"b", @"a", 7]), @"a b 7 a");
    STR(([NSString stringWithFormat:@"%.*f %*d %@ %p %hhd %lld %g", 1, 2.55, 6, 9, nil,
                                    (void *)0x1f, 300, -9000000000LL, 0.5]),
        @"2.5      9 (null) 0x1f 44 -9000000000 0.5");
    STR(([NSString stringWithFormat:@"%f %f %f %f %f %f %f %f %f %f %d %d %d %d %d %d %d", 1., 2.,
                                    3., 4., 5., 6., 7., 8., 9., 10., 1, 2, 3, 4, 5, 6, 7]),
        @"1.000000 2.000000 3.000000 4.000000 5.000000 6.000000 7.000000 8.000000 9.000000 "
        @"10.000000 1 2 3 4 5 6 7");
    STR(forward(@"%@-%d-%.1Lf", @"v", 3, 2.5L), @"v-3-2.5");
    STR(([NSString stringWithFormat:@"%.3s|%10@|%-6@|", "abcdef", @"r", @"l"]),
        @"abc|         r|l     |");
    NSMutableString *m = [NSMutableString string];
    [m appendString:@"hello"];
    [m appendFormat:@" %d", 5];
    [m insertString:@"é" atIndex:0];
    STR(m, @"éhello 5");
    [m deleteCharactersInRange:NSMakeRange(0, 1)];
    [m replaceCharactersInRange:NSMakeRange(0, 1) withString:@"J"];
    STR(m, @"Jello 5");
    NSString *c = [m copy];
    [m setString:@"new"];
    STR(c, @"Jello 5");
    [m appendString:m];
    STR(m, @"newnew");
    OK([m replaceOccurrencesOfString:@"new" withString:@"x" options:0
                               range:NSMakeRange(0, 6)] == 2);
    STR(m, @"xx");
    OK([[c copy] isEqual:c]);
    OK([[c mutableCopy] isKindOfClass:[NSMutableString class]]);
    OK([@"abc" compare:@"abd"] == -1 && [@"abc" compare:@"ab"] == 1 &&
       [@"ABC" caseInsensitiveCompare:@"abc"] == 0 &&
       [@"file10" localizedStandardCompare:@"file9"] == 1 &&
       [@"file10" compare:@"file9" options:64] == 1 && [@"a" localizedCompare:@"B"] == -1);
    OK([@"hello world" rangeOfString:@"o w"].location == 4 &&
       [@"hello" rangeOfString:@"z"].location == NSNotFound &&
       [@"hello" rangeOfString:@"L" options:1].location == 2 &&
       [@"hello" rangeOfString:@"l" options:4].location == 3 &&
       [@"x😀y" rangeOfString:@"y"].location == 3 &&
       [@"abcabc" rangeOfString:@"abc" options:0 range:NSMakeRange(1, 5)].location == 3);
    OK([@"hello" hasPrefix:@"he"] && [@"hello" hasSuffix:@"lo"] && ![@"he" hasPrefix:@"hello"] &&
       [@"hello" containsString:@"ell"]);
    STR([@"  hi \n"
            stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]],
        @"hi");
    OK([[@"a,b,,c" componentsSeparatedByString:@","] count] == 4);
    STR([[@"a b\tc" componentsSeparatedByCharactersInSet:[NSCharacterSet whitespaceCharacterSet]]
            componentsJoinedByString:@"+"],
        @"a+b+c");
    STR([@"straße Éa" uppercaseString], @"STRASSE ÉA");
    STR([@"hello wORLD it's" capitalizedString], @"Hello World It's");
    STR([@"aXbX" stringByReplacingOccurrencesOfString:@"X" withString:@"😀"], @"a😀b😀");
    OK([@"  42abc" intValue] == 42 && [@"-7" integerValue] == -7 &&
       [@"99999999999" intValue] == 2147483647 && [@"1.5e3x" doubleValue] == 1500 &&
       [@"abc" doubleValue] == 0 && [@"YES" boolValue] && ![@"no" boolValue] && [@"001" boolValue]);
    STR([@"/a/b.txt" lastPathComponent], @"b.txt");
    STR([@"/a/b.txt" pathExtension], @"txt");
    STR([@"/a/b.txt" stringByDeletingLastPathComponent], @"/a");
    STR([@"/a/b.txt" stringByDeletingPathExtension], @"/a/b");
    STR([@"/a/" stringByAppendingPathComponent:@"/c/"], @"/a/c");
    STR([@"" stringByAppendingPathComponent:@"c"], @"c");
    STR([@"/a" stringByAppendingPathExtension:@"x"], @"/a.x");
    STR([@"a" stringByDeletingLastPathComponent], @"");
    STR([@"/" lastPathComponent], @"/");
    OK([[@"/a/b" pathComponents] count] == 3);
    STR([@"a b&é"
            stringByAddingPercentEncodingWithAllowedCharacters:[NSCharacterSet
                                                                   URLQueryAllowedCharacterSet]],
        @"a%20b&%C3%A9");
    STR([@"a%20b%C3%A9" stringByRemovingPercentEncoding], @"a bé");
    OK([@"%zz" stringByRemovingPercentEncoding] == nil);
    NSData *d = [e dataUsingEncoding:4];
    OK([d length] == 7);
    STR([[NSString alloc] initWithData:d encoding:4], e);
    OK([[e dataUsingEncoding:10] length] == 10);
    OK([e dataUsingEncoding:1] == nil);
    char b[8];
    OK([e getCString:b maxLength:8 encoding:4] && ![e getCString:b maxLength:7 encoding:4]);
    OK([e lengthOfBytesUsingEncoding:4] == 7);
    OK([@"e\u0301x" rangeOfComposedCharacterSequenceAtIndex:0].length == 2 &&
       [@"👨‍👩‍👧x" rangeOfComposedCharacterSequenceAtIndex:3].length == 8 &&
       [@"🇩🇪🇫🇷" rangeOfComposedCharacterSequenceAtIndex:5].location == 4);
    Own *o = [Own new];
    OK([o isEqualToString:@"abc"] && [@"abc" isEqual:o] && !strcmp([o UTF8String], "abc") &&
       [o hash] == [@"abc" hash]);
    __block int lines = 0;
    [@"a\r\nb\nc" enumerateLinesUsingBlock:^(NSString *l, BOOL *stop) { lines += [l length]; }];
    OK(lines == 3);
    char *raw = malloc(3);
    raw[0] = 'x';
    raw[1] = 'y';
    raw[2] = 'z';
    STR([[NSString alloc] initWithBytesNoCopy:raw length:3 encoding:4 freeWhenDone:YES], @"xyz");
    NSMutableString *big = [NSMutableString string];
    for (int i = 0; i < 100000; i++)
        [big appendString:i % 1000 ? @"a" : @"é"];
    OK([big length] == 100000 && [big hash] == [[big copy] hash]);
    NSString *plain = [NSString stringWithUTF8String:"plain"];
    OK([plain UTF8String] == [plain UTF8String]);
    static const unichar uc[] = {0x6f22, 'a'};
    STR([NSString stringWithCharacters:uc length:2], @"漢a");
    OK([[NSString string] length] == 0 && *[[NSString string] UTF8String] == 0);
}

static void numbers(void) {
    STR([@(0.1) stringValue], @"0.1");
    STR([@(3.0) stringValue], @"3");
    STR([@(-1234567.891) description], @"-1234567.891");
    STR([@(1e20) description], @"1e+20");
    STR([@(0.1f) description], @"0.1");
    STR([@YES description], @"1");
    STR([@(18446744073709551615ULL) stringValue], @"18446744073709551615");
    STR([@(1e-7) stringValue], @"1e-07");
    OK([@5 isEqual:@5.0] && [@5 hash] == [@5.0 hash] && ![@5 isEqual:@5.5] && [@1 isEqual:@YES] &&
       [@(-1) compare:@(18446744073709551615ULL)] == -1 && ![@5 isEqual:@"5"]);
    OK([@3.9 intValue] == 3 && [@(-1) unsignedIntegerValue] == ~0UL && [@2 boolValue]);
    OK(!strcmp([@YES objCType], "c") && !strcmp([@5 objCType], "i") &&
       !strcmp([@5L objCType], "q") && !strcmp([@5.0 objCType], "d"));
    OK(@YES == (id)kCFBooleanTrue && [@YES class] != [@1 class]);
    NSRect r = {{1, 2}, {3, 4}};
    OK([[NSValue valueWithRect:r] rectValue].s.h == 4);
    OK([[NSValue valueWithRect:r] isEqual:[NSValue valueWithRect:r]]);

    struct {
        int a;
        double b;
    } q = {1, 2}, w;

    [[NSValue valueWithBytes:&q objCType:@encode(typeof(q))] getValue:&w];
    OK(w.a == 1 && w.b == 2);
    short sh;
    int i = 70000;
    CFTypeRef n = CFNumberCreate(0, 9, &i);
    OK(!CFNumberGetValue(n, 2, &sh));
    double dd;
    OK(CFNumberGetValue(n, 13, &dd) && dd == 70000);
    OK(CFGetTypeID(n) == CFNumberGetTypeID() &&
       CFGetTypeID(kCFBooleanTrue) == CFBooleanGetTypeID());
    CFRelease(n);
    OK([[NSNumber alloc] initWithBool:YES] == @YES);
}

static void collections(void) {
    NSArray *a = @[ @"b", @"a", @3 ];
    OK([a count] == 3 && [a[2] intValue] == 3 && [a indexOfObject:@"a"] == 1 &&
       [a indexOfObject:@"q"] == NSNotFound && [a containsObject:@3.0]);
    OK([a isEqual:[a mutableCopy]] && [a copy] == a && [a hash] == [[a mutableCopy] hash]);
    STR(([[@[ @"c", @"a", @"b" ] sortedArrayUsingSelector:@selector(compare:)]
            componentsJoinedByString:@""]),
        @"abc");
    OK([a isKindOfClass:[NSMutableArray class]] == NO);
    OK([@[] count] == 0 && [@[] firstObject] == nil && @[] != nil && [@{} count] == 0);
    STR([a description], @"(\n    b,\n    a,\n    3\n)");
    STR(([@{@"k" : @[ @"x y" ],
            @"a" : @1} description]),
        @"{\n    a = 1;\n    k =     (\n        \"x y\"\n    );\n}");
    NSMutableArray *m = [NSMutableArray array];
    for (int i = 0; i < 100000; i++)
        [m addObject:@(99999 - i)];
    [m sortUsingComparator:^NSInteger(id x, id y) { return [x compare:y]; }];
    long sum = 0;
    int k = 0;
    for (NSNumber *n in m) {
        sum += [n integerValue];
        if ([n intValue] != k++) {
            OK(!"order");
            break;
        }
    }

    OK(sum == 4999950000L);
    [m sortUsingComparator:^NSInteger(id x, id y) { return (NSInteger)(arc4random() % 3) - 1; }];
    OK([m count] == 100000);
    [m removeObjectsInRange:NSMakeRange(10, 99990)];
    OK([m count] == 10);
    [m removeAllObjects];
    m[0] = @"z";
    m[0] = @"y";
    m[1] = @"y";
    [m removeObject:@"y"];
    OK([m count] == 0);
    NSMutableDictionary *d = [NSMutableDictionary dictionary];
    for (int i = 0; i < 100000; i++)
        d[[NSString stringWithFormat:@"key%d", i]] = @(i);
    OK([d count] == 100000);
    int miss = 0;
    for (int i = 0; i < 100000; i++)
        if ([d[[NSString stringWithFormat:@"key%d", i]] intValue] != i)
            miss++;
    OK(!miss);
    for (int i = 0; i < 100000; i += 2)
        [d removeObjectForKey:[NSString stringWithFormat:@"key%d", i]];
    OK([d count] == 50000);
    miss = 0;
    for (int i = 0; i < 100000; i++) {
        id v = d[[NSString stringWithFormat:@"key%d", i]];
        if (i & 1 ? [v intValue] != i : v != nil)
            miss++;
    }

    OK(!miss);
    k = 0;
    for (NSString *s in d)
        k += [d[s] intValue] & 1;
    OK(k == 50000);

    NSMutableDictionary *h = [NSMutableDictionary dictionary];
    for (int r = 0; r < 20000; r++) {
        int n = arc4random() % 200;
        if (arc4random() & 1)
            h[thing(n)] = @(n);
        else
            [h removeObjectForKey:thing(n)];
        if (h[thing(n)] && [h[thing(n)] intValue] != n)
            miss++;
    }

    OK(!miss);
    k = 0;
    for (Thing *t in h) {
        k++;
        if ([h[t] intValue] != t->n)
            miss++;
    }

    OK(k == (int)[h count] && !miss);
    NSMutableString *key = [NSMutableString stringWithUTF8String:"k"];
    NSMutableDictionary *kd = [NSMutableDictionary dictionary];
    kd[key] = @1;
    [key appendString:@"2"];
    OK(kd[@"k"] && !kd[@"k2"]);
    OK(([@{@"a" : @1,
           @"b" : @2} isEqual:@{
           @"b" : @2,
           @"a" : @1
       }]) &&
       !(
           [@{@"a" : @1} isEqual:@{
               @"a" : @2
           }]));
    kd[@"k"] = nil;
    OK([kd count] == 0);
    OK([[NSDictionary dictionaryWithObjectsAndKeys:@1, @"a", @2, @"b", nil] count] == 2);
    STR((
            [[@{@"x" : @3,
                @"y" : @1,
                @"z" : @2} keysSortedByValueUsingSelector:@selector(compare:)]
                componentsJoinedByString:@""]),
        @"yzx");
    NSMutableSet *s = [NSMutableSet set];
    [s addObject:@"a"];
    [s addObject:@"a"];
    [s addObject:@"b"];
    OK([s count] == 2 && [s containsObject:@"b"]);
    [s intersectSet:[NSSet setWithObjects:@"b", @"c", nil]];
    OK([s count] == 1 && [s isEqual:[NSSet setWithObjects:@"b", nil]]);
    NSCountedSet *cs = [NSCountedSet new];
    [cs addObject:@"q"];
    [cs addObject:@"q"];
    OK([cs countForObject:@"q"] == 2 && [cs count] == 1);
    [cs removeObject:@"q"];
    OK([cs countForObject:@"q"] == 1);
    NSMutableOrderedSet *os = [NSMutableOrderedSet orderedSetWithArray:@[ @"c", @"a", @"c", @"b" ]];
    OK([os count] == 3);
    [os removeObject:@"a"];
    [os insertObject:@"d" atIndex:0];
    STR([[os array] componentsJoinedByString:@""], @"dcb");
    OK([os indexOfObject:@"b"] == 2);
    NSMutableIndexSet *is = [NSMutableIndexSet new];
    [is addIndex:3];
    [is addIndex:5];
    [is addIndex:4];
    [is addIndexesInRange:NSMakeRange(10, 5)];
    [is removeIndex:12];
    OK([is count] == 7 && [is firstIndex] == 3 && [is indexGreaterThanIndex:11] == 13 &&
       [is containsIndex:4] && ![is containsIndex:12] &&
       [is indexGreaterThanIndex:14] == NSNotFound);
    OK([a indexOfObjectPassingTest:^BOOL(id o, NSUInteger i, BOOL *stop) {
           return [o isEqual:@3];
       }] == 2);
    k = 0;
    for (id o in [a reverseObjectEnumerator])
        k = k * 10 + [o isEqual:@3];
    OK(k == 100);
    STR(([[[@[ @1, @2 ] valueForKey:@"stringValue"] description]
            stringByReplacingOccurrencesOfString:@"\n"
                                      withString:@""]),
        @"(    1,    2)");
}

static int raws;

static const void *keep(CFTypeRef a, const void *v) {
    raws++;
    return v;
}

static void drop(CFTypeRef a, const void *v) {
    raws--;
}

static void core(void) {
    CFTypeRef s = CFStringCreateWithCString(0, "héllo", 0x08000100);
    OK(CFStringGetLength(s) == 5 && CFGetTypeID(s) == CFStringGetTypeID() &&
       CFGetTypeID((__bridge CFTypeRef) @"x") == CFStringGetTypeID() &&
       CFEqual(s, (__bridge CFTypeRef) @"héllo"));
    char b[16];
    CFIndex used;
    OK(CFStringGetBytes(s, (CFRange){0, 5}, 0x08000100, 0, 0, b, 16, &used) == 5 && used == 6);
    OK(CFStringGetBytes(s, (CFRange){0, 5}, 0x600, '?', 0, b, 16, &used) == 5 && b[1] == '?');
    OK(CFStringGetCStringPtr((__bridge CFTypeRef) @"abc", 0x08000100) &&
       !CFStringGetCStringPtr(s, 0x08000100));
    CFTypeRef up = CFStringCreateMutableCopy(0, 0, s);
    CFStringUppercase(up, 0);
    STR((__bridge NSString *)up, @"HÉLLO");
    CFRelease(up);
    OK(CFGetRetainCount(s) == 1);
    CFRelease(s);
    long raw[] = {0, (long)keep, (long)drop, 0, 0, 0};
    CFTypeRef d = CFDictionaryCreateMutable(0, 0, 0, raw);
    for (long i = 1; i < 100; i++)
        CFDictionarySetValue(d, (void *)i, (void *)(i * 2));
    CFDictionaryAddValue(d, (void *)5, (void *)1);
    OK(CFDictionaryGetValue(d, (void *)5) == (void *)10 && raws == 99);
    CFDictionaryRemoveValue(d, (void *)5);
    OK(raws == 98 && CFDictionaryGetCount(d) == 98);
    CFRelease(d);
    OK(raws == 0);
    d = CFDictionaryCreateMutable(0, 0, kCFTypeDictionaryKeyCallBacks,
                                  kCFTypeDictionaryValueCallBacks);
    CFDictionarySetValue(d, (__bridge CFTypeRef) @"k", (__bridge CFTypeRef) @"v");
    STR(((__bridge NSDictionary *)d)[@"k"], @"v");
    OK(CFGetTypeID(d) == CFDictionaryGetTypeID());
    CFRelease(d);
    CFTypeRef f =
        CFStringCreateWithFormat(0, 0, (__bridge CFTypeRef) @"%@/%d", (__bridge CFTypeRef) @"p", 4);
    STR((__bridge NSString *)f, @"p/4");
    CFRelease(f);
    CFTypeRef by = CFDataCreate(0, "abc", 3);
    OK(CFGetTypeID(by) == CFDataGetTypeID() && [(__bridge NSData *)by length] == 3);
    CFRelease(by);
}

static void bytes(void) {
    NSData *d = [NSData dataWithBytes:"hello" length:5];
    STR([d base64EncodedStringWithOptions:0], @"aGVsbG8=");
    OK([[[NSData alloc] initWithBase64EncodedString:@"aGVsbG8=" options:0] isEqual:d] &&
       [[NSData alloc] initWithBase64EncodedString:@"a*" options:0] == nil &&
       [[[NSData alloc] initWithBase64EncodedString:@"aGVs\nbG8=" options:1] isEqual:d]);
    STR([d description], @"{length = 5, bytes = 0x68656c6c6f}");
    NSMutableData *m = [d mutableCopy];
    [m appendBytes:"!!" length:2];
    [m replaceBytesInRange:NSMakeRange(0, 1) withBytes:"JJ" length:2];
    OK([m length] == 8 && !memcmp([m bytes], "JJello!!", 8) && [d length] == 5);
    [m setLength:10];
    OK(((char *)[m mutableBytes])[9] == 0);
    OK([d rangeOfData:[NSData dataWithBytes:"lo" length:2] options:0 range:NSMakeRange(0, 5)]
           .location == 3);
    __block int gone = 0;
    @autoreleasepool {
        char *p = malloc(4);
        NSData *n = [[NSData alloc] initWithBytesNoCopy:p
                                                 length:4
                                            deallocator:^(void *q, NSUInteger l) {
                                                gone = q == p && l == 4;
                                                free(q);
                                            }];
        OK([n bytes] == p);
        n = nil;
    }

    OK(gone);
    @autoreleasepool {
        OK([[NSData dataWithBytesNoCopy:malloc(8) length:8] length] == 8);
    }
    NSError *e = nil;
    OK([NSString stringWithContentsOfFile:@"/nope/x" encoding:4 error:&e] == nil &&
       [e code] == 260);
    STR([e domain], @"NSCocoaErrorDomain");
    STR([[NSError errorWithDomain:@"D" code:5 userInfo:nil] localizedDescription],
        @"The operation couldn’t be completed. (D error 5.)");
    NSString *p = [NSString stringWithFormat:@"/tmp/yx-test-%d", getpid()];
    OK([@"fílé" writeToFile:p atomically:YES encoding:4 error:&e]);
    STR([NSString stringWithContentsOfFile:p encoding:4 error:nil], @"fílé");
    unlink([p UTF8String]);
    STR([[NSException exceptionWithName:@"N" reason:@"why" userInfo:nil] reason], @"why");
}

static long memory(void) {
    int fd = open("/proc/self/statm", 0);
    char b[64] = {0};
    read(fd, b, 63);
    close(fd);
    long a = 0, r = 0;
    char *p = b;
    while (*p != ' ')
        a = a * 10 + *p++ - 48;
    p++;
    while (*p != ' ')
        r = r * 10 + *p++ - 48;
    return r * 4;
}

static id fixed(void) {
    return @[
        @"x", @1, @2.5, @1.5f, @YES, @4000000000u, @-5L, @[ @"in" ],
        @{@"zeta" : @"1",
          @"beta" : @[ @"y" ],
          @"alpha" : @3},
        @18000000000000000000ull
    ];
}

static void laid_down(void) {
    NSArray *a = fixed();
    OK([a count] == 10 && [a isKindOfClass:[NSArray class]]);
    STR(a[0], @"x");
    OK([a[1] intValue] == 1 && [a[2] doubleValue] == 2.5 && [a[3] floatValue] == 1.5f &&
       [a[4] boolValue] && [a[5] longLongValue] == 4000000000 && [a[6] integerValue] == -5 &&
       [a[9] unsignedLongLongValue] == 18000000000000000000ull);
    OK(!strcmp([a[1] objCType], "i") && !strcmp([a[2] objCType], "d") &&
       !strcmp([a[3] objCType], "f") && !strcmp([a[9] objCType], "Q"));
    int n = 0;
    for (id o in a)
        n += o != nil;
    OK(n == 10 && [[a lastObject] isEqual:@18000000000000000000ull] &&
       [a containsObject:[NSNumber numberWithDouble:-5]]);
    id in = @[ @"in" ];
    OK([a indexOfObject:in] == 7);
    NSDictionary *d = a[8];
    OK([d count] == 3 && [d[@"alpha"] intValue] == 3 && !d[@"gamma"]);
    NSString *k = [NSString stringWithFormat:@"%@ta", @"be"], *y = d[k][0];
    STR(y, @"y");
    n = 0;
    for (id k in d)
        n += [d objectForKey:k] != nil;
    OK(n == 3);
    NSMutableArray *m = [a mutableCopy];
    [m addObject:@"more"];
    OK([m count] == 11 && [a count] == 10 && [a copy] == a);
    NSMutableDictionary *e = [d mutableCopy];
    e[@"beta"] = nil;
    OK([e count] == 2 && [d count] == 3);
    OK([[NSDictionary dictionaryWithDictionary:d] isEqual:d] &&
       [d isEqual:[NSDictionary dictionaryWithDictionary:d]] &&
       [a isEqual:[NSArray arrayWithArray:a]] && [@1 isEqual:[NSNumber numberWithInt:1]] &&
       [@1 hash] == [[NSNumber numberWithInt:1] hash]);
    __weak id w = a;
    OK(w == a);
    @autoreleasepool {
        for (int i = 0; i < 1000; i++) {
            id x = fixed();
            [m addObject:x];
        }
    }

    m = nil;
    OK([fixed() count] == 10);
}

int main(void) {
    @autoreleasepool {
        strings();
        numbers();
        collections();
        core();
        bytes();
        laid_down();
    }

    int before = freed;
    for (int i = 0; i < 1000; i++)
        @autoreleasepool {
            NSArray *a = @[ thing(1), thing(2) ];
            NSDictionary *d = @{@"a" : a, thing(3) : thing(4)};
            NSMutableArray *m = [a mutableCopy];
            [m addObject:[d mutableCopy]];
            [m removeObjectAtIndex:0];
            NSSet *s = [NSSet setWithArray:m];
            for (id x in s)
                (void)x;
            (void)[[m objectEnumerator] nextObject];
        }
    OK(freed - before == 4000);
    long start = 0;
    for (int r = 0; r < 60; r++) {
        for (int i = 0; i < 2000; i++)
            @autoreleasepool {
                NSString *s = [NSString stringWithFormat:@"%d é %@", i, @[ @(i + 1000), @"x" ]];
                [s UTF8String];
                NSData *d = [s dataUsingEncoding:4];
                (void)[[NSString alloc] initWithData:d encoding:4];
                [NSError errorWithDomain:s code:i userInfo:@{s : d}];
                [[s mutableCopy] appendString:@"q"];
            }
        if (r == 10)
            start = memory();
    }

    long grown = memory() - start;
    if (grown > 512) {
        bad++;
        printf("FAIL: memory grew by %ld KB\n", grown);
    }
    printf(bad ? "foundation1: %d problems\n" : "foundation1 ok\n", bad);
    return bad ? 1 : 0;
}
