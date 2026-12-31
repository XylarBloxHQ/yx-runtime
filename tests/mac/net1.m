#include "foundation.h"

@interface NSStream : NSObject
- (void)open;
- (void)close;
- (void)setDelegate:(id)d;
- (NSUInteger)streamStatus;
- (NSError *)streamError;
- (id)propertyForKey:(NSString *)k;
- (BOOL)setProperty:(id)v forKey:(NSString *)k;
- (void)scheduleInRunLoop:(id)l forMode:(id)m;
+ (void)getBoundStreamsWithBufferSize:(NSUInteger)n inputStream:(id *)i outputStream:(id *)o;
@end

@interface NSInputStream : NSStream
+ (id)inputStreamWithData:(NSData *)d;
+ (id)inputStreamWithFileAtPath:(NSString *)p;
- (id)initWithData:(NSData *)d;
- (NSInteger)read:(unsigned char *)b maxLength:(NSUInteger)n;
- (BOOL)hasBytesAvailable;
- (BOOL)getBuffer:(unsigned char **)b length:(NSUInteger *)n;
@end

@interface NSOutputStream : NSStream
+ (id)outputStreamToMemory;
+ (id)outputStreamToFileAtPath:(NSString *)p append:(BOOL)a;
+ (id)outputStreamToBuffer:(unsigned char *)b capacity:(NSUInteger)n;
- (NSInteger)write:(const unsigned char *)b maxLength:(NSUInteger)n;
- (BOOL)hasSpaceAvailable;
@end

@interface NSJSONSerialization : NSObject
+ (NSData *)dataWithJSONObject:(id)o options:(NSUInteger)p error:(NSError **)e;
+ (id)JSONObjectWithData:(NSData *)d options:(NSUInteger)p error:(NSError **)e;
+ (BOOL)isValidJSONObject:(id)o;
+ (id)JSONObjectWithStream:(id)s options:(NSUInteger)p error:(NSError **)e;
+ (NSInteger)writeJSONObject:(id)o toStream:(id)s options:(NSUInteger)p error:(NSError **)e;
@end

@interface NSArray (One)
+ (id)arrayWithObject:(id)o;
@end

extern NSString *const NSDefaultRunLoopMode;
extern NSString *const NSStreamDataWrittenToMemoryStreamKey;

int unlink(const char *);
void *dlsym(void *, const char *);

@interface Steps : NSInputStream {
    int left;
    NSUInteger status;
}
@end

@implementation Steps

- (id)init {
    if ((self = [super init]))
        left = 3;
    return self;
}

- (void)open {
    status = 2;
}

- (void)close {
    status = 6;
}

- (NSUInteger)streamStatus {
    return status;
}

- (BOOL)hasBytesAvailable {
    return left > 0;
}

- (NSInteger)read:(unsigned char *)b maxLength:(NSUInteger)n {
    if (!left) {
        status = 5;
        return 0;
    }
    static const char *t[] = {"]", "1,2", "["};
    const char *s = t[--left];
    NSInteger k = strlen(s);
    for (int i = 0; i < k; i++)
        b[i] = s[i];
    return k;
}

@end

@interface Listener : NSObject {
@public
    int opened, readable, end;
    NSMutableString *got;
}
@end

@implementation Listener

- (void)stream:(NSInputStream *)s handleEvent:(NSUInteger)e {
    if (e == 1)
        opened++;
    if (e == 16)
        end++;
    if (e == 2) {
        readable++;
        unsigned char b[5];
        NSInteger n = [s read:b maxLength:4];
        if (n > 0) {
            b[n] = 0;
            [got appendString:[NSString stringWithUTF8String:(char *)b]];
        }
    }
}

@end

static NSData *utf(const char *s) {
    return [NSData dataWithBytes:s length:strlen(s)];
}

static id parse(const char *s, NSUInteger o) {
    return [NSJSONSerialization JSONObjectWithData:utf(s) options:o error:nil];
}

static NSString *json(id o, NSUInteger p) {
    NSData *d = [NSJSONSerialization dataWithJSONObject:o options:p error:nil];
    return [[NSString alloc] initWithBytes:[d bytes] length:[d length] encoding:4];
}

static const char *why(const char *s) {
    NSError *e = nil;
    id o = [NSJSONSerialization JSONObjectWithData:utf(s) options:0 error:&e];
    if (o || !e || [e code] != 3840)
        return "none";
    return [[[e userInfo] objectForKey:@"NSDebugDescription"] UTF8String];
}

int main(void) {
    @autoreleasepool {
        NSDictionary *d = parse(
            " {\"a\": [1, -2.5, 1e3, true, false, null, 18446744073709551615, "
            "-9223372036854775808], \"t\": \"x\\n\\u00e9\\ud83d\\ude00/\\\"\", \"\\u0041\": {}} ",
            0);
        NSArray *a = [d objectForKey:@"a"];
        OK([a count] == 8);
        OK([[a objectAtIndex:0] longLongValue] == 1);
        OK([[a objectAtIndex:1] doubleValue] == -2.5);
        OK([[a objectAtIndex:2] doubleValue] == 1000);
        OK([[a objectAtIndex:3] boolValue] && ![[a objectAtIndex:4] boolValue]);
        OK([a objectAtIndex:5] == [NSNull null]);
        OK([[a objectAtIndex:6] unsignedLongLongValue] == ~0ull);
        OK([[a objectAtIndex:7] longLongValue] == -9223372036854775807ll - 1);
        STR([d objectForKey:@"t"], @"x\né😀/\"");
        OK([[d objectForKey:@"A"] count] == 0 && [d objectForKey:@"A"] != nil);
        STR(json(a, 0), @"[1,-2.5,1000,true,false,null,18446744073709551615,-9223372036854775808]");
        STR(json([NSArray arrayWithObject:@"a/b\"\\\t\001é😀"], 0),
            @"[\"a\\/b\\\"\\\\\\t\\u0001é😀\"]");
        STR(json([NSArray arrayWithObject:@"a/b"], 8), @"[\"a/b\"]");
        STR(json(@"x", 4), @"\"x\"");
        NSDictionary *k = parse("{\"b\":1,\"a\":[2,3],\"c\":{},\"d\":[]}", 0);
        STR(json(k, 2), @"{\"a\":[2,3],\"b\":1,\"c\":{},\"d\":[]}");
        STR(json(k, 3), @"{\n"
                         "  \"a\" : [\n"
                         "    2,\n"
                         "    3\n"
                         "  ],\n"
                         "  \"b\" : 1,\n"
                         "  \"c\" : {\n"
                         "\n"
                         "  },\n"
                         "  \"d\" : [\n"
                         "\n"
                         "  ]\n"
                         "}");
        STR(json([NSArray arrayWithObject:[NSNumber numberWithDouble:0.1]], 0), @"[0.1]");
        STR(json([NSArray arrayWithObject:[NSNumber numberWithBool:YES]], 0), @"[true]");
        STR(json([NSArray arrayWithObject:[NSNumber numberWithInt:1]], 0), @"[1]");
        id m = parse("{\"l\":[1]}", 1);
        [m setObject:@"v" forKey:@"n"];
        [[m objectForKey:@"l"] addObject:@"w"];
        OK([m count] == 2 && [[m objectForKey:@"l"] count] == 2);
        id ms = parse("[\"q\"]", 2);
        [[ms objectAtIndex:0] appendString:@"r"];
        STR([ms objectAtIndex:0], @"qr");
        for (int i = 0; i < 2; i++)
            printf("%s\n", why(i ? "[1,2" : "{\"a\" 1}"));
        OK(!strcmp(why("[1]x"), "Garbage at end around line 1, column 3."));
        OK(!strcmp(why(""), "Unexpected end of file"));
        const char *wrong[] = {"[01]",          "[1.]",  "[+1]",       "[\"\t\"]",      "[\"\\x\"]",
                               "[\"\\ud800\"]", "[1,]",  "{\"a\":1,}", "[nul]",         "3",
                               "[1e999]",       "[\"a]", "{1:2}",      "[\"\\u12g4\"]", "\xff[]",
                               "[-]",           "[1 2]"};
        for (int i = 0; i < sizeof wrong / sizeof *wrong; i++)
            if (!strcmp(why(wrong[i]), "none")) {
                bad++;
                printf("FAIL: %s was taken\n", wrong[i]);
            }
        OK([parse("3", 4) intValue] == 3);
        OK(parse("[]", 0) != nil);
        static char deep[4000];
        for (int i = 0; i < 1500; i++)
            deep[i] = '[';
        OK(strcmp(why(deep), "none"));
        unsigned short wide[] = {0xfeff, '[', '"', 0xe9, '"', ']'};
        STR([[NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:wide length:12]
                                             options:0
                                               error:nil] objectAtIndex:0],
            @"é");
        OK([NSJSONSerialization isValidJSONObject:k]);
        OK(![NSJSONSerialization isValidJSONObject:@"x"]);
        OK(![NSJSONSerialization isValidJSONObject:[NSArray arrayWithObject:[NSData data]]]);
        OK(![NSJSONSerialization
            isValidJSONObject:[NSArray arrayWithObject:[NSNumber numberWithDouble:0.0 / 0.0]]]);
        OK(![NSJSONSerialization
            isValidJSONObject:[NSDictionary dictionaryWithObject:@"a"
                                                          forKey:[NSNumber numberWithInt:1]]]);
        int thrown = !dlsym((void *)-2, "objc_exception_throw");
        if (thrown)
            printf("not checked: exceptions\n");
        else
            @try {
                json([NSArray arrayWithObject:[NSData data]], 0);
            } @catch (NSException *e) {
                thrown = 1;
                printf("%s\n", [[e reason] UTF8String]);
            }
        OK(thrown);

        unsigned char b[64];
        NSInputStream *i = [NSInputStream inputStreamWithData:utf("hello world")];
        OK([i streamStatus] == 0 && [i read:b maxLength:5] == -1);
        [i open];
        OK([i streamStatus] == 2 && [i hasBytesAvailable]);
        OK([i read:b maxLength:5] == 5 && b[4] == 'o');
        unsigned char *p;
        NSUInteger n;
        OK([i getBuffer:&p length:&n] && n == 6 && p[0] == ' ');
        OK([i read:b maxLength:64] == 6 && ![i hasBytesAvailable] && [i read:b maxLength:64] == 0 &&
           [i streamStatus] == 5);
        [i close];
        OK([i streamStatus] == 6 && [i read:b maxLength:1] == -1);
        NSString *path = @"/tmp/yx-net1";
        NSOutputStream *o = [NSOutputStream outputStreamToFileAtPath:path append:NO];
        [o open];
        OK([o write:(void *)"one" maxLength:3] == 3);
        [o close];
        o = [NSOutputStream outputStreamToFileAtPath:path append:YES];
        [o open];
        OK([o write:(void *)"two" maxLength:3] == 3);
        [o close];
        i = [NSInputStream inputStreamWithFileAtPath:path];
        [i open];
        OK([i read:b maxLength:64] == 6 && b[3] == 't');
        OK(![i hasBytesAvailable]);
        [i close];
        unlink("/tmp/yx-net1");
        i = [NSInputStream inputStreamWithFileAtPath:path];
        [i open];
        OK([i streamStatus] == 7 && [[i streamError] code] == 260);
        o = [NSOutputStream outputStreamToMemory];
        [o open];
        OK([NSJSONSerialization writeJSONObject:k toStream:o options:2 error:nil] == 31);
        OK([[o propertyForKey:NSStreamDataWrittenToMemoryStreamKey] length] == 31);
        o = [NSOutputStream outputStreamToBuffer:b capacity:4];
        [o open];
        OK([o write:(void *)"abcdef" maxLength:6] == 4 && ![o hasSpaceAvailable]);
        OK([[NSJSONSerialization JSONObjectWithStream:[Steps new] options:0 error:nil] count] == 2);
        Listener *l = [Listener new];
        l->got = [NSMutableString string];
        i = [[NSInputStream alloc] initWithData:utf("0123456789")];
        [i setDelegate:l];
        [i scheduleInRunLoop:[NSRunLoop currentRunLoop] forMode:NSDefaultRunLoopMode];
        [i open];
        for (int t = 0; t < 20 && !l->end; t++)
            CFRunLoopRunInMode((__bridge CFTypeRef)NSDefaultRunLoopMode, 0.05, 1);
        STR(l->got, @"0123456789");
        OK(l->opened == 1 && l->end == 1 && l->readable == 3);
        [i close];
        NSInputStream *pi;
        NSOutputStream *po;
        [NSStream getBoundStreamsWithBufferSize:4 inputStream:&pi outputStream:&po];
        [pi open];
        [po open];
        OK([po write:(void *)"abcdef" maxLength:6] == 4);
        OK([pi read:b maxLength:64] == 4);
        [po close];
        OK([pi read:b maxLength:64] == 0);
        printf(bad ? "net1: %d wrong\n" : "net1: all right\n", bad);
        return bad != 0;
    }
}
