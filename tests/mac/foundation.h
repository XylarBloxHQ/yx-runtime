typedef signed char BOOL;
typedef unsigned long NSUInteger;
typedef long NSInteger;
typedef unsigned short unichar;
typedef double NSTimeInterval;

#define YES ((BOOL)1)
#define NO ((BOOL)0)
#define nil ((void *)0)
#define NSNotFound 0x7fffffffffffffffL

typedef struct _NSRange {
    NSUInteger location, length;
} NSRange;

typedef struct {
    double x, y;
} NSPoint;

typedef struct {
    double w, h;
} NSSize;

typedef struct {
    NSPoint o;
    NSSize s;
} NSRect;

static inline NSRange NSMakeRange(NSUInteger a, NSUInteger n) {
    return (NSRange){a, n};
}

typedef struct _NSZone NSZone;

typedef struct {
    unsigned long state;
    id __unsafe_unretained *itemsPtr;
    unsigned long *mutationsPtr;
    unsigned long extra[5];
} NSFastEnumerationState;

int open(const char *, int, ...);
int printf(const char *, ...);
int snprintf(char *, unsigned long, const char *, ...);
int strcmp(const char *, const char *);
int fflush(void *);
unsigned long strlen(const char *);
void *malloc(unsigned long);
void free(void *);
int memcmp(const void *, const void *, unsigned long);
int usleep(unsigned);
unsigned arc4random(void);
int unlink(const char *);
int getpid(void);
void exit(int);
int write(int, const void *, unsigned long);
int pipe(int *);
int close(int);
long read(int, void *, unsigned long);

static int bad;

#define OK(...)                                                   \
    do {                                                          \
        if (!(__VA_ARGS__)) {                                     \
            bad++;                                                \
            printf("FAIL line %d: %s\n", __LINE__, #__VA_ARGS__); \
        }                                                         \
    } while (0)

#define STR(a, b)                                                                                \
    do {                                                                                         \
        id _a = (a);                                                                             \
        if (![(NSString *)_a isEqualToString:b]) {                                               \
            bad++;                                                                               \
            printf("FAIL line %d: %s is \"%s\"\n", __LINE__, #a, [[_a description] UTF8String]); \
        }                                                                                        \
    } while (0)

@class NSString, NSArray, NSDictionary, NSEnumerator, NSData, NSError, NSCharacterSet, NSSet,
    NSIndexSet, NSDate, NSURL;

@protocol NSCopying
- (id)copyWithZone:(NSZone *)z;
@end

@protocol NSFastEnumeration
- (NSUInteger)countByEnumeratingWithState:(NSFastEnumerationState *)s
                                  objects:(id __unsafe_unretained[])b
                                    count:(NSUInteger)n;
@end

__attribute__((objc_root_class))
@interface NSObject {
    Class isa;
}
+ (id)alloc;
+ (id)new;
- (id)init;
- (void)dealloc;
+ (Class)class;
- (Class)class;
- (BOOL)respondsToSelector:(SEL)s;
- (BOOL)isKindOfClass:(Class)c;
- (BOOL)isEqual:(id)o;
- (NSUInteger)hash;
- (id)copy;
- (id)mutableCopy;
- (NSString *)description;
- (id)performSelector:(SEL)s;
- (id)performSelector:(SEL)s withObject:(id)o;
@end

typedef NSInteger (^NSComparator)(id, id);

@interface NSString : NSObject <NSCopying>
+ (id)string;
+ (id)stringWithUTF8String:(const char *)s;
+ (id)stringWithFormat:(NSString *)f, ...;
+ (id)stringWithString:(NSString *)s;
+ (id)stringWithCString:(const char *)s encoding:(NSUInteger)e;
+ (id)stringWithCharacters:(const unichar *)c length:(NSUInteger)n;
+ (id)stringWithContentsOfFile:(NSString *)p
                      encoding:(NSUInteger)e
                         error:(NSError *__autoreleasing *)x;
- (id)initWithBytes:(const void *)b length:(NSUInteger)n encoding:(NSUInteger)e;
- (id)initWithBytesNoCopy:(void *)b
                   length:(NSUInteger)n
                 encoding:(NSUInteger)e
             freeWhenDone:(BOOL)f;
- (id)initWithFormat:(NSString *)f, ...;
- (id)initWithString:(NSString *)s;
- (id)initWithData:(NSData *)d encoding:(NSUInteger)e;
- (id)initWithFormat:(NSString *)f arguments:(__builtin_va_list)a;
- (NSUInteger)length;
- (unichar)characterAtIndex:(NSUInteger)i;
- (const char *)UTF8String;
- (BOOL)isEqualToString:(NSString *)s;
- (NSInteger)compare:(NSString *)s;
- (NSInteger)compare:(NSString *)s options:(NSUInteger)o;
- (NSInteger)caseInsensitiveCompare:(NSString *)s;
- (NSInteger)localizedStandardCompare:(NSString *)s;
- (NSInteger)localizedCompare:(NSString *)s;
- (BOOL)hasPrefix:(NSString *)s;
- (BOOL)hasSuffix:(NSString *)s;
- (BOOL)containsString:(NSString *)s;
- (NSRange)rangeOfString:(NSString *)s;
- (NSRange)rangeOfString:(NSString *)s options:(NSUInteger)o;
- (NSRange)rangeOfString:(NSString *)s options:(NSUInteger)o range:(NSRange)r;
- (NSRange)rangeOfCharacterFromSet:(NSCharacterSet *)s;
- (NSRange)rangeOfComposedCharacterSequenceAtIndex:(NSUInteger)i;
- (NSString *)substringFromIndex:(NSUInteger)i;
- (NSString *)substringToIndex:(NSUInteger)i;
- (NSString *)substringWithRange:(NSRange)r;
- (NSString *)stringByAppendingString:(NSString *)s;
- (NSString *)stringByAppendingFormat:(NSString *)f, ...;
- (NSArray *)componentsSeparatedByString:(NSString *)s;
- (NSArray *)componentsSeparatedByCharactersInSet:(NSCharacterSet *)s;
- (NSString *)stringByReplacingOccurrencesOfString:(NSString *)a withString:(NSString *)b;
- (NSString *)stringByReplacingOccurrencesOfString:(NSString *)a
                                        withString:(NSString *)b
                                           options:(NSUInteger)o
                                             range:(NSRange)r;
- (NSString *)stringByTrimmingCharactersInSet:(NSCharacterSet *)s;
- (NSString *)uppercaseString;
- (NSString *)lowercaseString;
- (NSString *)capitalizedString;
- (double)doubleValue;
- (int)intValue;
- (long long)longLongValue;
- (NSInteger)integerValue;
- (BOOL)boolValue;
- (NSData *)dataUsingEncoding:(NSUInteger)e;
- (const char *)cStringUsingEncoding:(NSUInteger)e;
- (BOOL)getCString:(char *)b maxLength:(NSUInteger)n encoding:(NSUInteger)e;
- (NSUInteger)lengthOfBytesUsingEncoding:(NSUInteger)e;
- (NSString *)lastPathComponent;
- (NSString *)pathExtension;
- (NSString *)stringByDeletingLastPathComponent;
- (NSString *)stringByDeletingPathExtension;
- (NSString *)stringByAppendingPathComponent:(NSString *)s;
- (NSString *)stringByAppendingPathExtension:(NSString *)s;
- (NSArray *)pathComponents;
- (NSString *)stringByExpandingTildeInPath;
- (NSString *)stringByAddingPercentEncodingWithAllowedCharacters:(NSCharacterSet *)s;
- (NSString *)stringByRemovingPercentEncoding;
- (BOOL)writeToFile:(NSString *)p
         atomically:(BOOL)a
           encoding:(NSUInteger)e
              error:(NSError *__autoreleasing *)x;
- (void)enumerateLinesUsingBlock:(void (^)(NSString *, BOOL *))b;
@end

@interface NSMutableString : NSString
+ (id)stringWithCapacity:(NSUInteger)n;
- (void)appendString:(NSString *)s;
- (void)appendFormat:(NSString *)f, ...;
- (void)insertString:(NSString *)s atIndex:(NSUInteger)i;
- (void)deleteCharactersInRange:(NSRange)r;
- (void)replaceCharactersInRange:(NSRange)r withString:(NSString *)s;
- (NSUInteger)replaceOccurrencesOfString:(NSString *)a
                              withString:(NSString *)b
                                 options:(NSUInteger)o
                                   range:(NSRange)r;
- (void)setString:(NSString *)s;
@end

@interface NSConstantString : NSString
@end

@interface NSCharacterSet : NSObject
+ (id)whitespaceCharacterSet;
+ (id)whitespaceAndNewlineCharacterSet;
+ (id)newlineCharacterSet;
+ (id)decimalDigitCharacterSet;
+ (id)alphanumericCharacterSet;
+ (id)characterSetWithCharactersInString:(NSString *)s;
+ (id)URLQueryAllowedCharacterSet;
- (NSCharacterSet *)invertedSet;
- (BOOL)characterIsMember:(unichar)c;
@end

@interface NSValue : NSObject
+ (id)valueWithPointer:(const void *)p;
+ (id)valueWithBytes:(const void *)p objCType:(const char *)t;
+ (id)valueWithRect:(NSRect)r;
- (NSRect)rectValue;
- (void *)pointerValue;
- (void)getValue:(void *)p;
- (const char *)objCType;
@end

@interface NSNumber : NSValue
+ (id)numberWithInt:(int)v;
+ (id)numberWithBool:(BOOL)v;
+ (id)numberWithChar:(char)v;
+ (id)numberWithDouble:(double)v;
+ (id)numberWithFloat:(float)v;
+ (id)numberWithInteger:(NSInteger)v;
+ (id)numberWithUnsignedInteger:(NSUInteger)v;
+ (id)numberWithUnsignedInt:(unsigned)v;
+ (id)numberWithLong:(long)v;
+ (id)numberWithLongLong:(long long)v;
+ (id)numberWithUnsignedLongLong:(unsigned long long)v;
- (id)initWithInt:(int)v;
- (id)initWithBool:(BOOL)v;
- (int)intValue;
- (BOOL)boolValue;
- (double)doubleValue;
- (float)floatValue;
- (NSInteger)integerValue;
- (NSUInteger)unsignedIntegerValue;
- (unsigned long long)unsignedLongLongValue;
- (NSString *)stringValue;
- (NSInteger)compare:(NSNumber *)n;
@end

@interface NSNull : NSObject
+ (NSNull *)null;
@end

@interface NSArray : NSObject <NSCopying, NSFastEnumeration>
+ (id)array;
+ (id)arrayWithObjects:(id)o, ...;
+ (id)arrayWithObjects:(const id[])o count:(NSUInteger)n;
+ (id)arrayWithArray:(NSArray *)a;
- (NSUInteger)count;
- (id)objectAtIndex:(NSUInteger)i;
- (id)objectAtIndexedSubscript:(NSUInteger)i;
- (id)firstObject;
- (id)lastObject;
- (BOOL)containsObject:(id)o;
- (NSUInteger)indexOfObject:(id)o;
- (NSString *)componentsJoinedByString:(NSString *)s;
- (NSArray *)sortedArrayUsingSelector:(SEL)s;
- (NSArray *)sortedArrayUsingComparator:(NSComparator)c;
- (NSArray *)subarrayWithRange:(NSRange)r;
- (NSArray *)arrayByAddingObject:(id)o;
- (NSEnumerator *)objectEnumerator;
- (NSEnumerator *)reverseObjectEnumerator;
- (void)enumerateObjectsUsingBlock:(void (^)(id, NSUInteger, BOOL *))b;
- (NSUInteger)indexOfObjectPassingTest:(BOOL (^)(id, NSUInteger, BOOL *))b;
- (NSIndexSet *)indexesOfObjectsPassingTest:(BOOL (^)(id, NSUInteger, BOOL *))b;
- (BOOL)isEqualToArray:(NSArray *)a;
- (BOOL)writeToFile:(NSString *)p atomically:(BOOL)a;
- (id)valueForKey:(NSString *)k;
@end

@interface NSMutableArray : NSArray
+ (id)arrayWithCapacity:(NSUInteger)n;
- (void)addObject:(id)o;
- (void)insertObject:(id)o atIndex:(NSUInteger)i;
- (void)removeObjectAtIndex:(NSUInteger)i;
- (void)removeLastObject;
- (void)removeAllObjects;
- (void)removeObject:(id)o;
- (void)replaceObjectAtIndex:(NSUInteger)i withObject:(id)o;
- (void)setObject:(id)o atIndexedSubscript:(NSUInteger)i;
- (void)sortUsingSelector:(SEL)s;
- (void)sortUsingComparator:(NSComparator)c;
- (void)addObjectsFromArray:(NSArray *)a;
- (void)removeObjectsInRange:(NSRange)r;
- (void)removeObjectsInArray:(NSArray *)a;
- (void)exchangeObjectAtIndex:(NSUInteger)a withObjectAtIndex:(NSUInteger)b;
@end

@interface NSEnumerator : NSObject <NSFastEnumeration>
- (id)nextObject;
- (NSArray *)allObjects;
@end

@interface NSDictionary : NSObject <NSCopying, NSFastEnumeration>
+ (id)dictionary;
+ (id)dictionaryWithObjectsAndKeys:(id)o, ...;
+ (id)dictionaryWithObjects:(const id[])o forKeys:(const id<NSCopying>[])k count:(NSUInteger)n;
+ (id)dictionaryWithObject:(id)o forKey:(id)k;
+ (id)dictionaryWithDictionary:(NSDictionary *)d;
+ (id)dictionaryWithContentsOfFile:(NSString *)p;
- (NSUInteger)count;
- (id)objectForKey:(id)k;
- (id)objectForKeyedSubscript:(id)k;
- (NSArray *)allKeys;
- (NSArray *)allValues;
- (NSEnumerator *)keyEnumerator;
- (BOOL)isEqualToDictionary:(NSDictionary *)d;
- (void)enumerateKeysAndObjectsUsingBlock:(void (^)(id, id, BOOL *))b;
- (NSArray *)keysSortedByValueUsingSelector:(SEL)s;
- (id)valueForKey:(NSString *)k;
- (BOOL)writeToFile:(NSString *)p atomically:(BOOL)a;
@end

@interface NSMutableDictionary : NSDictionary
+ (id)dictionaryWithCapacity:(NSUInteger)n;
- (void)setObject:(id)o forKey:(id)k;
- (void)setObject:(id)o forKeyedSubscript:(id)k;
- (void)removeObjectForKey:(id)k;
- (void)removeAllObjects;
- (void)addEntriesFromDictionary:(NSDictionary *)d;
@end

@interface NSSet : NSObject <NSCopying, NSFastEnumeration>
+ (id)set;
+ (id)setWithArray:(NSArray *)a;
+ (id)setWithObjects:(id)o, ...;
- (NSUInteger)count;
- (BOOL)containsObject:(id)o;
- (id)member:(id)o;
- (NSArray *)allObjects;
- (BOOL)isSubsetOfSet:(NSSet *)s;
@end

@interface NSMutableSet : NSSet
- (void)addObject:(id)o;
- (void)removeObject:(id)o;
- (void)unionSet:(NSSet *)s;
- (void)minusSet:(NSSet *)s;
- (void)intersectSet:(NSSet *)s;
@end

@interface NSCountedSet : NSMutableSet
- (NSUInteger)countForObject:(id)o;
@end

@interface NSOrderedSet : NSObject <NSFastEnumeration>
+ (id)orderedSetWithArray:(NSArray *)a;
- (NSUInteger)count;
- (id)objectAtIndex:(NSUInteger)i;
- (NSArray *)array;
- (NSUInteger)indexOfObject:(id)o;
@end

@interface NSMutableOrderedSet : NSOrderedSet
- (void)removeObject:(id)o;
- (void)insertObject:(id)o atIndex:(NSUInteger)i;
- (void)addObject:(id)o;
@end

@interface NSIndexSet : NSObject
+ (id)indexSetWithIndexesInRange:(NSRange)r;
- (NSUInteger)count;
- (NSUInteger)firstIndex;
- (NSUInteger)indexGreaterThanIndex:(NSUInteger)i;
- (BOOL)containsIndex:(NSUInteger)i;
@end

@interface NSMutableIndexSet : NSIndexSet
- (void)addIndex:(NSUInteger)i;
- (void)removeIndex:(NSUInteger)i;
- (void)addIndexesInRange:(NSRange)r;
@end

@interface NSData : NSObject <NSCopying>
+ (id)data;
+ (id)dataWithBytes:(const void *)b length:(NSUInteger)n;
+ (id)dataWithBytesNoCopy:(void *)b length:(NSUInteger)n;
+ (id)dataWithContentsOfFile:(NSString *)p;
- (id)initWithBytesNoCopy:(void *)b
                   length:(NSUInteger)n
              deallocator:(void (^)(void *, NSUInteger))d;
- (id)initWithBase64EncodedString:(NSString *)s options:(NSUInteger)o;
- (NSUInteger)length;
- (const void *)bytes;
- (BOOL)isEqualToData:(NSData *)d;
- (NSString *)base64EncodedStringWithOptions:(NSUInteger)o;
- (NSData *)subdataWithRange:(NSRange)r;
- (NSRange)rangeOfData:(NSData *)d options:(NSUInteger)o range:(NSRange)r;
- (BOOL)writeToFile:(NSString *)p atomically:(BOOL)a;
@end

@interface NSMutableData : NSData
+ (id)dataWithLength:(NSUInteger)n;
- (void)appendBytes:(const void *)b length:(NSUInteger)n;
- (void)appendData:(NSData *)d;
- (void *)mutableBytes;
- (void)setLength:(NSUInteger)n;
- (void)replaceBytesInRange:(NSRange)r withBytes:(const void *)b length:(NSUInteger)n;
@end

@interface NSError : NSObject
+ (id)errorWithDomain:(NSString *)d code:(NSInteger)c userInfo:(NSDictionary *)u;
- (NSString *)domain;
- (NSInteger)code;
- (NSDictionary *)userInfo;
- (NSString *)localizedDescription;
@end

@interface NSException : NSObject
+ (id)exceptionWithName:(NSString *)n reason:(NSString *)r userInfo:(NSDictionary *)u;
+ (void)raise:(NSString *)n format:(NSString *)f, ...;
- (NSString *)name;
- (NSString *)reason;
- (void)raise;
@end

void NSSetUncaughtExceptionHandler(void (*)(NSException *));
void (*NSGetUncaughtExceptionHandler(void))(NSException *);

typedef const void *CFTypeRef;
typedef long CFIndex;
typedef unsigned long CFTypeID;

typedef struct {
    CFIndex location, length;
} CFRange;

extern const CFTypeRef kCFAllocatorDefault;
extern const CFTypeRef kCFAllocatorNull;
extern const CFTypeRef kCFBooleanTrue;
extern const long kCFTypeDictionaryKeyCallBacks[];
extern const long kCFTypeDictionaryValueCallBacks[];
extern const long kCFTypeArrayCallBacks[];

extern CFTypeRef CFRetain(CFTypeRef);
extern CFTypeRef CFStringCreateWithCString(CFTypeRef, const char *, unsigned);
extern CFTypeRef CFStringCreateWithFormat(CFTypeRef, CFTypeRef, CFTypeRef, ...);
extern CFTypeRef CFNumberCreate(CFTypeRef, CFIndex, const void *);
extern CFTypeRef CFDictionaryCreateMutable(CFTypeRef, CFIndex, const void *, const void *);
extern CFTypeRef CFArrayCreate(CFTypeRef, const void **, CFIndex, const void *);
extern CFTypeRef CFDictionaryGetValue(CFTypeRef, const void *);
extern CFTypeRef CFArrayGetValueAtIndex(CFTypeRef, CFIndex);
extern CFTypeRef CFStringCreateMutableCopy(CFTypeRef, CFIndex, CFTypeRef);
extern CFTypeRef CFDataCreate(CFTypeRef, const void *, CFIndex);
extern void CFRelease(CFTypeRef);
extern void CFDictionarySetValue(CFTypeRef, const void *, const void *);
extern void CFDictionaryAddValue(CFTypeRef, const void *, const void *);
extern void CFDictionaryRemoveValue(CFTypeRef, const void *);
extern void CFStringUppercase(CFTypeRef, CFTypeRef);
extern CFTypeID CFGetTypeID(CFTypeRef);
extern CFTypeID CFStringGetTypeID(void);
extern CFTypeID CFNumberGetTypeID(void);
extern CFTypeID CFBooleanGetTypeID(void);
extern CFTypeID CFArrayGetTypeID(void);
extern CFTypeID CFDictionaryGetTypeID(void);
extern CFTypeID CFDataGetTypeID(void);
extern unsigned char CFEqual(CFTypeRef, CFTypeRef);
extern unsigned char CFNumberGetValue(CFTypeRef, CFIndex, void *);
extern unsigned char CFStringGetCString(CFTypeRef, char *, CFIndex, unsigned);
extern CFIndex CFStringGetLength(CFTypeRef);
extern CFIndex CFGetRetainCount(CFTypeRef);
extern CFIndex CFDictionaryGetCount(CFTypeRef);
extern CFIndex CFStringGetBytes(CFTypeRef, CFRange, unsigned, unsigned char, unsigned char, void *,
                                CFIndex, CFIndex *);
extern const char *CFStringGetCStringPtr(CFTypeRef, unsigned);
extern void NSLog(NSString *, ...);

@interface NSRunLoop : NSObject
+ (id)currentRunLoop;
+ (id)mainRunLoop;
- (void)run;
- (void)runUntilDate:(NSDate *)d;
- (BOOL)runMode:(NSString *)m beforeDate:(NSDate *)d;
- (void)addTimer:(id)t forMode:(NSString *)m;
- (void)addPort:(id)p forMode:(NSString *)m;
- (NSString *)currentMode;
- (void)performBlock:(void (^)(void))b;
- (void)performInModes:(NSArray *)m block:(void (^)(void))b;
@end

@interface NSTimer : NSObject
+ (id)scheduledTimerWithTimeInterval:(double)s
                              target:(id)t
                            selector:(SEL)q
                            userInfo:(id)u
                             repeats:(BOOL)r;
+ (id)scheduledTimerWithTimeInterval:(double)s repeats:(BOOL)r block:(void (^)(NSTimer *))b;
+ (id)timerWithTimeInterval:(double)s repeats:(BOOL)r block:(void (^)(NSTimer *))b;
- (void)invalidate;
- (BOOL)isValid;
- (id)userInfo;
- (NSDate *)fireDate;
- (void)fire;
@end

@interface NSPort : NSObject
+ (id)port;
@end

@interface NSObject (Later)
- (void)performSelector:(SEL)s withObject:(id)o afterDelay:(double)d;
+ (void)cancelPreviousPerformRequestsWithTarget:(id)t;
+ (void)cancelPreviousPerformRequestsWithTarget:(id)t selector:(SEL)s object:(id)o;
- (void)performSelectorOnMainThread:(SEL)s withObject:(id)o waitUntilDone:(BOOL)w;
@end

extern NSString *const NSDefaultRunLoopMode;
extern NSString *const NSRunLoopCommonModes;
extern const CFTypeRef kCFRunLoopDefaultMode;
extern const CFTypeRef kCFRunLoopCommonModes;

extern CFTypeRef CFRunLoopGetCurrent(void);
extern CFTypeRef CFRunLoopGetMain(void);
extern CFTypeRef CFRunLoopSourceCreate(CFTypeRef, long, void *);
extern CFTypeRef CFRunLoopObserverCreateWithHandler(CFTypeRef, unsigned long, unsigned char, long,
                                                    void (^)(CFTypeRef, unsigned long));
extern CFTypeRef CFRunLoopTimerCreate(CFTypeRef, double, double, unsigned long, long,
                                      void (*)(CFTypeRef, void *), void *);
extern int CFRunLoopRunInMode(CFTypeRef, double, unsigned char);
extern void CFRunLoopStop(CFTypeRef);
extern void CFRunLoopWakeUp(CFTypeRef);
extern void CFRunLoopAddSource(CFTypeRef, CFTypeRef, CFTypeRef);
extern void CFRunLoopRemoveSource(CFTypeRef, CFTypeRef, CFTypeRef);
extern void CFRunLoopAddObserver(CFTypeRef, CFTypeRef, CFTypeRef);
extern void CFRunLoopRemoveObserver(CFTypeRef, CFTypeRef, CFTypeRef);
extern void CFRunLoopAddTimer(CFTypeRef, CFTypeRef, CFTypeRef);
extern void CFRunLoopSourceSignal(CFTypeRef);
extern void CFRunLoopRun(void);
extern void CFRunLoopPerformBlock(CFTypeRef, CFTypeRef, void (^)(void));
extern void CFRunLoopSourceInvalidate(CFTypeRef);
extern double CFAbsoluteTimeGetCurrent(void);

typedef struct {
    void *a[8];
} PthreadAttr;

int pthread_create(void **, const void *, void *(*)(void *), void *);
int pthread_join(void *, void **);
int pthread_main_np(void);
unsigned long long clock_gettime_nsec_np(int);

@protocol OS_dispatch_queue
@end

typedef id<OS_dispatch_queue> dispatch_queue_t;

extern struct dispatch_queue_s {
    int x;
} _dispatch_main_q;

void dispatch_async(id, void (^)(void));
void dispatch_after(unsigned long, id, void (^)(void));
unsigned long dispatch_time(unsigned long, long);
id dispatch_get_global_queue(long, unsigned long);

#define MAINQ ((__bridge id)(void *)&_dispatch_main_q)

@interface NSDate : NSObject
+ (id)date;
+ (id)dateWithTimeIntervalSinceNow:(double)t;
+ (id)dateWithTimeIntervalSince1970:(double)t;
+ (id)distantFuture;
+ (id)distantPast;
- (double)timeIntervalSinceReferenceDate;
- (double)timeIntervalSince1970;
- (double)timeIntervalSinceNow;
- (double)timeIntervalSinceDate:(NSDate *)d;
- (NSInteger)compare:(NSDate *)d;
- (NSDate *)dateByAddingTimeInterval:(double)t;
@end

@interface NSTimeZone : NSObject
+ (id)timeZoneWithName:(NSString *)n;
+ (id)timeZoneForSecondsFromGMT:(NSInteger)s;
+ (id)localTimeZone;
- (NSInteger)secondsFromGMTForDate:(NSDate *)d;
- (NSString *)name;
- (NSString *)abbreviationForDate:(NSDate *)d;
@end

@interface NSLocale : NSObject
+ (id)currentLocale;
+ (id)localeWithLocaleIdentifier:(NSString *)s;
+ (id)preferredLanguages;
- (NSString *)localeIdentifier;
- (id)objectForKey:(id)k;
@end

extern NSString *const NSLocaleCountryCode;

@interface NSDateFormatter : NSObject
- (void)setDateFormat:(NSString *)f;
- (void)setTimeZone:(NSTimeZone *)z;
- (void)setLocale:(NSLocale *)l;
- (NSString *)stringFromDate:(NSDate *)d;
- (NSDate *)dateFromString:(NSString *)s;
- (void)setDateStyle:(NSUInteger)s;
- (void)setTimeStyle:(NSUInteger)s;
@end

@interface NSISO8601DateFormatter : NSObject
- (NSString *)stringFromDate:(NSDate *)d;
- (NSDate *)dateFromString:(NSString *)s;
@end

@interface NSNumberFormatter : NSObject
- (void)setNumberStyle:(NSUInteger)s;
- (void)setMaximumFractionDigits:(NSUInteger)n;
- (NSString *)stringFromNumber:(NSNumber *)n;
- (NSNumber *)numberFromString:(NSString *)s;
@end

@interface NSDateComponents : NSObject
@property NSInteger year, month, day, hour, minute, second, weekday;
@end

@interface NSCalendar : NSObject
+ (id)currentCalendar;
+ (id)calendarWithIdentifier:(NSString *)i;
- (void)setTimeZone:(NSTimeZone *)z;
- (NSDateComponents *)components:(NSUInteger)u fromDate:(NSDate *)d;
- (NSDateComponents *)components:(NSUInteger)u
                        fromDate:(NSDate *)a
                          toDate:(NSDate *)b
                         options:(NSUInteger)o;
- (NSDate *)dateFromComponents:(NSDateComponents *)c;
- (NSDate *)dateByAddingUnit:(NSUInteger)u
                       value:(NSInteger)n
                      toDate:(NSDate *)d
                     options:(NSUInteger)o;
- (NSDate *)startOfDayForDate:(NSDate *)d;
@end

@interface NSURL : NSObject
+ (id)URLWithString:(NSString *)s;
+ (id)URLWithString:(NSString *)s relativeToURL:(NSURL *)u;
+ (id)fileURLWithPath:(NSString *)p;
+ (id)fileURLWithPath:(NSString *)p isDirectory:(BOOL)d;
- (NSString *)absoluteString;
- (NSString *)scheme;
- (NSString *)host;
- (NSNumber *)port;
- (NSString *)path;
- (NSString *)query;
- (NSString *)fragment;
- (NSString *)user;
- (NSString *)lastPathComponent;
- (NSURL *)URLByAppendingPathComponent:(NSString *)s;
- (NSURL *)URLByDeletingLastPathComponent;
- (NSURL *)URLByDeletingPathExtension;
- (BOOL)isFileURL;
- (BOOL)getResourceValue:(id __autoreleasing *)v
                  forKey:(NSString *)k
                   error:(NSError *__autoreleasing *)e;
- (NSDictionary *)resourceValuesForKeys:(NSArray *)k error:(NSError *__autoreleasing *)e;
- (BOOL)checkResourceIsReachableAndReturnError:(NSError *__autoreleasing *)e;
@end

@interface NSURLQueryItem : NSObject
+ (id)queryItemWithName:(NSString *)n value:(NSString *)v;
- (NSString *)name;
- (NSString *)value;
@end

@interface NSURLComponents : NSObject
+ (id)componentsWithString:(NSString *)s;
- (NSURL *)URL;
- (NSArray *)queryItems;
- (void)setQueryItems:(NSArray *)a;
- (NSString *)string;
- (void)setHost:(NSString *)h;
- (void)setScheme:(NSString *)h;
- (void)setPath:(NSString *)h;
@end

@interface NSURLRequest : NSObject
+ (id)requestWithURL:(NSURL *)u;
- (NSURL *)URL;
- (NSString *)HTTPMethod;
- (NSDictionary *)allHTTPHeaderFields;
- (NSString *)valueForHTTPHeaderField:(NSString *)n;
- (NSData *)HTTPBody;
- (double)timeoutInterval;
@end

@interface NSMutableURLRequest : NSURLRequest
- (void)setHTTPMethod:(NSString *)m;
- (void)setValue:(NSString *)v forHTTPHeaderField:(NSString *)n;
- (void)addValue:(NSString *)v forHTTPHeaderField:(NSString *)n;
- (void)setHTTPBody:(NSData *)d;
@end

@interface NSThread : NSObject
+ (id)currentThread;
+ (id)mainThread;
+ (BOOL)isMainThread;
+ (void)detachNewThreadSelector:(SEL)s toTarget:(id)t withObject:(id)o;
+ (void)sleepForTimeInterval:(double)t;
+ (void)exit;
- (id)initWithTarget:(id)t selector:(SEL)s object:(id)o;
- (id)initWithBlock:(void (^)(void))b;
- (void)start;
- (BOOL)isFinished;
- (void)setName:(NSString *)n;
- (NSString *)name;
- (NSMutableDictionary *)threadDictionary;
@end

@interface NSObject (Threads)
- (void)performSelector:(SEL)s onThread:(NSThread *)t withObject:(id)o waitUntilDone:(BOOL)w;
- (void)performSelectorInBackground:(SEL)s withObject:(id)o;
@end

@interface NSLock : NSObject
- (void)lock;
- (void)unlock;
- (BOOL)tryLock;
- (BOOL)lockBeforeDate:(NSDate *)d;
@end

@interface NSRecursiveLock : NSLock
@end

@interface NSCondition : NSLock
- (void)wait;
- (void)signal;
- (BOOL)waitUntilDate:(NSDate *)d;
@end

@interface NSConditionLock : NSLock
- (id)initWithCondition:(NSInteger)c;
- (void)lockWhenCondition:(NSInteger)c;
- (void)unlockWithCondition:(NSInteger)c;
@end

@interface NSOperation : NSObject
- (void)start;
- (void)main;
- (void)cancel;
- (BOOL)isCancelled;
- (BOOL)isFinished;
- (void)addDependency:(NSOperation *)o;
- (void)setCompletionBlock:(void (^)(void))b;
- (void)waitUntilFinished;
- (void)setQueuePriority:(NSInteger)p;
@end

@interface NSBlockOperation : NSOperation
+ (id)blockOperationWithBlock:(void (^)(void))b;
@end

@interface NSOperationQueue : NSObject
+ (id)mainQueue;
+ (id)currentQueue;
- (void)addOperation:(NSOperation *)o;
- (void)addOperationWithBlock:(void (^)(void))b;
- (void)addOperations:(NSArray *)a waitUntilFinished:(BOOL)w;
- (void)setMaxConcurrentOperationCount:(NSInteger)n;
- (void)waitUntilAllOperationsAreFinished;
- (void)setSuspended:(BOOL)s;
- (NSUInteger)operationCount;
- (void)cancelAllOperations;
@end

@interface NSNotification : NSObject
- (NSString *)name;
- (id)object;
- (NSDictionary *)userInfo;
@end

@interface NSNotificationCenter : NSObject
+ (id)defaultCenter;
- (void)addObserver:(id)o selector:(SEL)s name:(NSString *)n object:(id)x;
- (id)addObserverForName:(NSString *)n
                  object:(id)o
                   queue:(NSOperationQueue *)q
              usingBlock:(void (^)(NSNotification *))b;
- (void)removeObserver:(id)o;
- (void)postNotificationName:(NSString *)n object:(id)o;
- (void)postNotificationName:(NSString *)n object:(id)o userInfo:(NSDictionary *)u;
@end

@interface NSDistributedNotificationCenter : NSNotificationCenter
- (void)postNotificationName:(NSString *)n
                      object:(id)o
                    userInfo:(NSDictionary *)u
          deliverImmediately:(BOOL)d;
@end

@interface NSObject (Keys)
- (id)valueForKey:(NSString *)k;
- (id)valueForKeyPath:(NSString *)k;
- (void)setValue:(id)v forKey:(NSString *)k;
- (void)setValue:(id)v forKeyPath:(NSString *)k;
- (void)addObserver:(id)o forKeyPath:(NSString *)k options:(NSUInteger)n context:(void *)c;
- (void)removeObserver:(id)o forKeyPath:(NSString *)k;
- (void)observeValueForKeyPath:(NSString *)k
                      ofObject:(id)o
                        change:(NSDictionary *)c
                       context:(void *)x;
- (void)willChangeValueForKey:(NSString *)k;
- (void)didChangeValueForKey:(NSString *)k;
@end

@interface NSSortDescriptor : NSObject
+ (id)sortDescriptorWithKey:(NSString *)k ascending:(BOOL)a;
@end

@interface NSArray (Sort)
- (NSArray *)sortedArrayUsingDescriptors:(NSArray *)d;
@end

@interface NSBundle : NSObject
+ (id)mainBundle;
+ (id)bundleWithPath:(NSString *)p;
+ (id)bundleForClass:(Class)c;
- (NSString *)bundlePath;
- (NSString *)bundleIdentifier;
- (NSString *)resourcePath;
- (NSString *)executablePath;
- (NSDictionary *)infoDictionary;
- (id)objectForInfoDictionaryKey:(NSString *)k;
- (NSString *)pathForResource:(NSString *)n ofType:(NSString *)t;
- (NSURL *)URLForResource:(NSString *)n withExtension:(NSString *)t;
- (NSString *)localizedStringForKey:(NSString *)k value:(NSString *)v table:(NSString *)t;
- (NSArray *)preferredLocalizations;
@end

@interface NSPropertyListSerialization : NSObject
+ (NSData *)dataWithPropertyList:(id)o
                          format:(NSUInteger)f
                         options:(NSUInteger)x
                           error:(NSError *__autoreleasing *)e;
+ (id)propertyListWithData:(NSData *)d
                   options:(NSUInteger)o
                    format:(NSUInteger *)f
                     error:(NSError *__autoreleasing *)e;
@end

typedef struct {
    long major, minor, patch;
} NSOperatingSystemVersion;

@interface NSProcessInfo : NSObject
+ (id)processInfo;
- (NSString *)processName;
- (int)processIdentifier;
- (NSArray *)arguments;
- (NSDictionary *)environment;
- (NSOperatingSystemVersion)operatingSystemVersion;
- (BOOL)isOperatingSystemAtLeastVersion:(NSOperatingSystemVersion)v;
- (NSUInteger)processorCount;
- (unsigned long long)physicalMemory;
- (NSString *)globallyUniqueString;
- (NSString *)operatingSystemVersionString;
- (double)systemUptime;
- (id)beginActivityWithOptions:(unsigned long)o reason:(NSString *)r;
- (void)endActivity:(id)a;
- (NSInteger)thermalState;
@end

@interface NSUUID : NSObject
+ (id)UUID;
- (id)initWithUUIDString:(NSString *)s;
- (NSString *)UUIDString;
@end

@interface NSUserDefaults : NSObject
+ (id)standardUserDefaults;
- (id)initWithSuiteName:(NSString *)n;
- (id)objectForKey:(NSString *)k;
- (void)setObject:(id)o forKey:(NSString *)k;
- (void)setInteger:(NSInteger)i forKey:(NSString *)k;
- (void)setBool:(BOOL)b forKey:(NSString *)k;
- (NSInteger)integerForKey:(NSString *)k;
- (BOOL)boolForKey:(NSString *)k;
- (double)doubleForKey:(NSString *)k;
- (NSString *)stringForKey:(NSString *)k;
- (void)removeObjectForKey:(NSString *)k;
- (void)registerDefaults:(NSDictionary *)d;
- (BOOL)synchronize;
- (NSDictionary *)persistentDomainForName:(NSString *)n;
- (void)removePersistentDomainForName:(NSString *)n;
@end

@interface NSDirectoryEnumerator : NSEnumerator
- (void)skipDescendants;
@end

@interface NSFileManager : NSObject
+ (id)defaultManager;
- (BOOL)fileExistsAtPath:(NSString *)p;
- (BOOL)fileExistsAtPath:(NSString *)p isDirectory:(BOOL *)d;
- (BOOL)createDirectoryAtPath:(NSString *)p
    withIntermediateDirectories:(BOOL)i
                     attributes:(NSDictionary *)a
                          error:(NSError *__autoreleasing *)e;
- (BOOL)createFileAtPath:(NSString *)p contents:(NSData *)d attributes:(NSDictionary *)a;
- (NSArray *)contentsOfDirectoryAtPath:(NSString *)p error:(NSError *__autoreleasing *)e;
- (NSDirectoryEnumerator *)enumeratorAtPath:(NSString *)p;
- (BOOL)removeItemAtPath:(NSString *)p error:(NSError *__autoreleasing *)e;
- (BOOL)moveItemAtPath:(NSString *)a toPath:(NSString *)b error:(NSError *__autoreleasing *)e;
- (BOOL)copyItemAtPath:(NSString *)a toPath:(NSString *)b error:(NSError *__autoreleasing *)e;
- (NSDictionary *)attributesOfItemAtPath:(NSString *)p error:(NSError *__autoreleasing *)e;
- (NSData *)contentsAtPath:(NSString *)p;
- (NSArray *)URLsForDirectory:(NSUInteger)d inDomains:(NSUInteger)m;
- (NSURL *)URLForDirectory:(NSUInteger)d
                  inDomain:(NSUInteger)m
         appropriateForURL:(NSURL *)u
                    create:(BOOL)c
                     error:(NSError *__autoreleasing *)e;
- (BOOL)contentsEqualAtPath:(NSString *)a andPath:(NSString *)b;
@end

extern NSArray *NSSearchPathForDirectoriesInDomains(NSUInteger, NSUInteger, BOOL);
extern NSString *NSTemporaryDirectory(void);
extern NSString *NSHomeDirectory(void);

extern NSString *const NSFilePosixPermissions;
extern NSString *const NSURLContentTypeKey;
extern NSString *const NSURLVolumeAvailableCapacityForImportantUsageKey;

extern CFTypeRef CFBundleGetMainBundle(void);
extern CFTypeRef CFBundleCopyExecutableURL(CFTypeRef);
extern CFTypeRef CFBundleCopyResourcesDirectoryURL(CFTypeRef);
extern CFTypeRef CFUUIDCreate(CFTypeRef);
extern CFTypeRef CFUUIDCreateString(CFTypeRef, CFTypeRef);
extern CFTypeRef CFUUIDGetConstantUUIDWithBytes(CFTypeRef, unsigned char, unsigned char,
                                                unsigned char, unsigned char, unsigned char,
                                                unsigned char, unsigned char, unsigned char,
                                                unsigned char, unsigned char, unsigned char,
                                                unsigned char, unsigned char, unsigned char,
                                                unsigned char, unsigned char);
extern CFTypeRef CFPreferencesCopyAppValue(CFTypeRef, CFTypeRef);
extern CFTypeRef CFURLCreateWithFileSystemPath(CFTypeRef, CFTypeRef, long, unsigned char);
extern unsigned char CFURLGetFileSystemRepresentation(CFTypeRef, unsigned char, unsigned char *,
                                                      long);

extern const CFTypeRef kCFPreferencesCurrentApplication;
