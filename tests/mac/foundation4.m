#include "foundation.h"

struct pw {
    char *name, *pass;
    unsigned uid, gid;
    long change;
    char *class, *gecos, *dir, *shell;
    long expire;
};

struct pw *getpwuid(unsigned);
int getpwuid_r(unsigned, struct pw *, char *, unsigned long, struct pw **);
unsigned getuid(void);
char *getenv(const char *);
int strcmp(const char *, const char *);

static NSString *root;

static NSString *in(NSString *n) {
    return [root stringByAppendingPathComponent:n];
}

static NSFileManager *fm;

static void put(NSString *n, NSString *t) {
    [fm createDirectoryAtPath:[in(n) stringByDeletingLastPathComponent]
        withIntermediateDirectories:YES
                         attributes:nil
                              error:nil];
    OK([t writeToFile:in(n) atomically:NO encoding:4 error:nil]);
}

static void lists(void) {
    NSMutableDictionary *big = [NSMutableDictionary dictionary];
    for (int i = 0; i < 400; i++)
        big[[NSString stringWithFormat:@"k%d", i]] = @(i * 1000003L);
    NSDictionary *d = @{
        @"s" : @"a<b>&\"é😀",
        @"n" : @(-5),
        @"big" : @(1L << 40),
        @"u" : @(18446744073709551615ULL),
        @"r" : @0.1,
        @"y" : @YES,
        @"f" : @NO,
        @"d" : [@"bytes" dataUsingEncoding:4],
        @"t" : [NSDate dateWithTimeIntervalSince1970:1700000000],
        @"a" : @[ @1, @[], @{}, @"x" ],
        @"many" : big
    };

    for (int f = 100; f <= 200; f += 100) {
        NSUInteger got = 0;
        NSData *x = [NSPropertyListSerialization dataWithPropertyList:d
                                                               format:f
                                                              options:0
                                                                error:nil];
        id o = [NSPropertyListSerialization propertyListWithData:x options:0 format:&got error:nil];
        OK([o isEqual:d] && got == f);
        OK(o[@"y"] == (id)kCFBooleanTrue);
        int crashes = 0;
        NSUInteger n = [x length];
        for (NSUInteger i = 0; i < 3000; i++)
            @autoreleasepool {
                NSMutableData *m = [x mutableCopy];
                for (int k = 0; k < 3; k++)
                    ((unsigned char *)[m mutableBytes])[arc4random() % n] = arc4random();
                [NSPropertyListSerialization propertyListWithData:m
                                                          options:i % 3
                                                           format:nil
                                                            error:nil];
                if (i < n)
                    [NSPropertyListSerialization
                        propertyListWithData:[x subdataWithRange:NSMakeRange(0, i)]
                                     options:0
                                      format:nil
                                       error:nil];
            }
    }

    NSError *e = nil;
    OK([NSPropertyListSerialization dataWithPropertyList:@{@"x" : [NSNull null]}
                                                  format:100
                                                 options:0
                                                   error:&e] == nil &&
       e);
    e = nil;
    OK([NSPropertyListSerialization
           propertyListWithData:[@"<plist><dict><key>a</key></dict></plist>" dataUsingEncoding:4]
                        options:0
                         format:nil
                          error:&e] == nil &&
       [e code] == 3840);
    id o = [NSPropertyListSerialization
        propertyListWithData:[@"/* c */ { a = 1; \"b c\" = (x, \"y\\n\\U00e9\", <0aff>); // end\n"
                               " }" dataUsingEncoding:4]
                     options:0
                      format:nil
                       error:nil];
    STR(o[@"a"], @"1");
    STR(o[@"b c"][1], @"y\né");
    OK([o[@"b c"][2] length] == 2);
    id m = [NSPropertyListSerialization
        propertyListWithData:[@"<plist><array><string>&#65;<![CDATA[<b>]]></string><integer>0x1F</"
                              @"integer></array></plist>" dataUsingEncoding:4]
                     options:2
                      format:nil
                       error:nil];
    [m[0] appendString:@"!"];
    STR(m[0], @"A<b>!");
    OK([m[1] intValue] == 31);
    OK([d writeToFile:in(@"d.plist") atomically:YES] &&
       [[NSDictionary dictionaryWithContentsOfFile:in(@"d.plist")] isEqual:d]);
}

static void bundles(void) {
    put(@"X.app/Contents/Info.plist",
        @"<?xml "
        @"version=\"1.0\"?><plist><dict><key>CFBundleIdentifier</key><string>org.test.x</"
        @"string><key>CFBundleExecutable</key><string>x</string><key>CFBundleDevelopmentRegion</"
        @"key><string>en</string></dict></plist>");
    put(@"X.app/Contents/MacOS/x", @"");
    put(@"X.app/Contents/Resources/a.txt", @"1");
    put(@"X.app/Contents/Resources/en.lproj/Localizable.strings", @"\"hi\" = \"Hello\"; // c\n");
    put(@"X.app/Contents/Resources/en.lproj/b.txt", @"2");
    NSBundle *b = [NSBundle bundleWithPath:in(@"X.app")];
    OK(b == [NSBundle bundleWithPath:in(@"X.app/")]);
    STR([b bundleIdentifier], @"org.test.x");
    STR([b localizedStringForKey:@"hi" value:nil table:nil], @"Hello");
    STR([b localizedStringForKey:@"no" value:@"dflt" table:nil], @"dflt");
    STR([b localizedStringForKey:@"no" value:@"" table:nil], @"no");
    OK([[b pathForResource:@"a" ofType:@"txt"] hasSuffix:@"X.app/Contents/Resources/a.txt"] &&
       [[b pathForResource:@"b.txt" ofType:nil] hasSuffix:@"en.lproj/b.txt"] &&
       ![b pathForResource:@"zz" ofType:@"txt"]);
    OK([[b executablePath] hasSuffix:@"MacOS/x"] &&
       [[b resourcePath] hasSuffix:@"X.app/Contents/Resources"]);
    OK([NSBundle bundleWithPath:@"/no/such"] == nil);
    OK([[[NSBundle mainBundle] bundlePath] hasSuffix:@"tests/mac"] &&
       [[[NSBundle mainBundle] executablePath] hasSuffix:@"foundation4"] &&
       [NSBundle bundleForClass:[NSString class]] == [NSBundle mainBundle] &&
       CFBundleGetMainBundle() == (__bridge CFTypeRef)[NSBundle mainBundle]);
    CFTypeRef u = CFBundleCopyExecutableURL(CFBundleGetMainBundle());
    unsigned char p[1024];
    OK(CFURLGetFileSystemRepresentation(u, 1, p, 1024) && p[0] == '/' &&
       !CFURLGetFileSystemRepresentation(u, 1, p, 5));
    CFRelease(u);
}

static void files(void) {
    BOOL dir = NO;
    OK([fm fileExistsAtPath:root isDirectory:&dir] && dir && ![fm fileExistsAtPath:in(@"none")]);
    put(@"t/one", @"1");
    put(@"t/sub/two", @"22");
    put(@"t/sub/deep/three", @"333");
    NSMutableArray *v = [NSMutableArray array];
    for (NSString *s in [fm enumeratorAtPath:in(@"t")])
        [v addObject:s];
    STR([v componentsJoinedByString:@" "], @"one sub sub/deep sub/deep/three sub/two");
    NSError *e = nil;
    OK([fm copyItemAtPath:in(@"t") toPath:in(@"c") error:&e] && [fm contentsEqualAtPath:in(@"t")
                                                                                andPath:in(@"c")]);
    OK(![fm copyItemAtPath:in(@"t") toPath:in(@"c") error:&e] && [e code] == 516);
    OK([fm moveItemAtPath:in(@"c") toPath:in(@"m") error:nil] && ![fm fileExistsAtPath:in(@"c")]);
    OK([fm removeItemAtPath:in(@"m") error:nil] && ![fm removeItemAtPath:in(@"m") error:&e] &&
       [e code] == 4);
    OK([fm createFileAtPath:in(@"p")
                   contents:[@"abc" dataUsingEncoding:4]
                 attributes:@{
                     NSFilePosixPermissions : @0600
                 }]);
    NSDictionary *a = [fm attributesOfItemAtPath:in(@"p") error:nil];
    OK([a[NSFilePosixPermissions] intValue] == 0600 && [a[@"NSFileSize"] intValue] == 3 &&
       [a[@"NSFileModificationDate"] timeIntervalSinceNow] > -5);
    NSURL *u = [NSURL fileURLWithPath:in(@"p")];
    id s = nil;
    OK([u getResourceValue:&s forKey:@"NSURLFileSizeKey" error:nil] && [s intValue] == 3);
    OK([[u resourceValuesForKeys:@[ NSURLVolumeAvailableCapacityForImportantUsageKey ]
                           error:nil][NSURLVolumeAvailableCapacityForImportantUsageKey]
           longLongValue] > 0);
    OK([u checkResourceIsReachableAndReturnError:nil] &&
       ![[NSURL fileURLWithPath:@"/nope"] checkResourceIsReachableAndReturnError:&e]);
    STR([NSSearchPathForDirectoriesInDomains(14, 1, YES) firstObject],
        [NSHomeDirectory() stringByAppendingPathComponent:@"Library/Application Support"]);
    {
        const char *h = [NSHomeDirectory() UTF8String];
        char b[4096];
        struct pw p, *q = 0;
        OK(!strcmp(getpwuid(getuid())->dir, h) && !strcmp(getenv("HOME"), h) &&
           !getpwuid_r(getuid(), &p, b, sizeof b, &q) && q == &p && !strcmp(p.dir, h) &&
           !strcmp(getpwuid(0)->dir, "/root"));
    }

    OK([NSTemporaryDirectory() hasSuffix:@"/"] &&
       [[[fm URLsForDirectory:13 inDomains:1][0] path] hasSuffix:@"Library/Caches"] &&
       [fm URLForDirectory:9 inDomain:1 appropriateForURL:nil create:YES error:nil]);
}

static void settings(void) {
    NSString *n = [NSString stringWithFormat:@"org.yx.test%d", getpid()];
    NSUserDefaults *d = [[NSUserDefaults alloc] initWithSuiteName:n];
    [d registerDefaults:@{@"reg" : @5, @"over" : @"a"}];
    OK([d integerForKey:@"reg"] == 5);
    [d setObject:@"b" forKey:@"over"];
    [d setBool:YES forKey:@"yes"];
    [d setObject:@{@"in" : @[ @1 ]} forKey:@"dict"];
    [d setInteger:42 forKey:@"num"];
    STR([d stringForKey:@"num"], @"42");
    STR([d objectForKey:@"over"], @"b");
    [d synchronize];
    NSString *f = [NSHomeDirectory()
        stringByAppendingPathComponent:[NSString
                                           stringWithFormat:@"Library/Preferences/%@.plist", n]];
    NSDictionary *x = [NSDictionary dictionaryWithContentsOfFile:f];
    OK([x count] == 4 && [x[@"dict"][@"in"][0] intValue] == 1);
    OK([@{@"other" : @7} writeToFile:f atomically:YES]);
    [d synchronize];
    OK([d integerForKey:@"other"] == 7 && [d objectForKey:@"num"] == nil &&
       [d boolForKey:@"yes"] == NO);
    [d setInteger:3 forKey:@"mine"];
    OK([@{@"other" : @8, @"theirs" : @9} writeToFile:f atomically:YES]);
    [d synchronize];
    OK([[NSDictionary dictionaryWithContentsOfFile:f] isEqual:@{
           @"other" : @8,
           @"theirs" : @9,
           @"mine" : @3
       }] &&
       [d integerForKey:@"theirs"] == 9);
    [d removeObjectForKey:@"other"];
    OK([d objectForKey:@"other"] == nil);
    [d synchronize];
    [fm removeItemAtPath:f error:nil];
    OK([[[NSUserDefaults standardUserDefaults] objectForKey:@"AppleLanguages"] count] > 0);
    CFTypeRef l = CFPreferencesCopyAppValue((__bridge CFTypeRef) @"AppleLanguages",
                                            kCFPreferencesCurrentApplication);
    OK(l);
    CFRelease(l);
}

static void facts(void) {
    NSProcessInfo *p = [NSProcessInfo processInfo];
    STR([p processName], @"foundation4");
    OK([p processIdentifier] == getpid() && [[p arguments] count] >= 1 &&
       [[p environment] count] > 0 && [p processorCount] >= 1 && [p physicalMemory] > 1 << 28);
    NSOperatingSystemVersion v = [p operatingSystemVersion];
    OK(v.major >= 12 && v.minor >= 0 && v.patch >= 0);
    OK([p isOperatingSystemAtLeastVersion:v] &&
       [p isOperatingSystemAtLeastVersion:(NSOperatingSystemVersion){11, 3, 0}] &&
       ![p isOperatingSystemAtLeastVersion:(NSOperatingSystemVersion){v.major, v.minor + 1, 0}]);
    id a = [p beginActivityWithOptions:0xff reason:@"x"];
    OK(a);
    [p endActivity:a];
    NSUUID *u = [NSUUID UUID];
    OK([[u UUIDString] length] == 36 &&
       [[[NSUUID alloc] initWithUUIDString:[u UUIDString]] isEqual:u] &&
       ![[[NSUUID UUID] UUIDString] isEqual:[u UUIDString]] &&
       [[NSUUID alloc] initWithUUIDString:@"x"] == nil);
    CFTypeRef c =
        CFUUIDGetConstantUUIDWithBytes(0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16);
    CFTypeRef s = CFUUIDCreateString(0, c);
    STR((__bridge NSString *)s, @"01020304-0506-0708-090A-0B0C0D0E0F10");
    CFRelease(s);
}

int main(void) {
    @autoreleasepool {
        fm = [NSFileManager defaultManager];
        root = [NSTemporaryDirectory() stringByAppendingPathComponent:[[NSUUID UUID] UUIDString]];
        OK([fm createDirectoryAtPath:root
            withIntermediateDirectories:YES
                             attributes:nil
                                  error:nil]);
    }

    void (*all[])(void) = {lists, bundles, files, settings, facts};
    for (int i = 0; i < 5; i++)
        @autoreleasepool {
            all[i]();
        }
    @autoreleasepool {
        OK([fm removeItemAtPath:root error:nil]);
    }
    printf(bad ? "foundation4: %d problems\n" : "foundation4 ok\n", bad);
    return bad ? 1 : 0;
}
