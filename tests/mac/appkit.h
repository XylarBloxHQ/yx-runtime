typedef signed char BOOL;
typedef unsigned long NSUInteger;
typedef long NSInteger;
typedef double CGFloat;

typedef struct {
    CGFloat x, y;
} NSPoint;

typedef struct {
    CGFloat width, height;
} NSSize;

typedef struct {
    NSPoint origin;
    NSSize size;
} NSRect;

typedef struct {
    NSUInteger location, length;
} NSRange;

typedef unsigned short unichar;

#define YES ((BOOL)1)
#define NO ((BOOL)0)
#define nil ((id)0)
#define R(x, y, w, h) ((NSRect){{x, y}, {w, h}})

int printf(const char *, ...);
int strcmp(const char *, const char *);
char *getenv(const char *);
void exit(int) __attribute__((noreturn));
void *memset(void *, int, unsigned long);
int open(const char *, int, ...);
long write(int, const void *, unsigned long);
unsigned long strlen(const char *);
int system(const char *);
unsigned usleep(unsigned);
int snprintf(char *, unsigned long, const char *, ...);
int strncmp(const char *, const char *, unsigned long);
double fabs(double);
int fflush(void *);

typedef struct dispatch_queue_s *dispatch_queue_t;

extern struct dispatch_queue_s _dispatch_main_q;

unsigned long long dispatch_time(unsigned long long, long long);
void dispatch_after(unsigned long long, dispatch_queue_t, void (^)(void));
void dispatch_async(dispatch_queue_t, void (^)(void));

@class NSString, NSArray, NSWindow, NSView, NSEvent, NSImage, NSColor, NSFont, NSScreen, CALayer,
    NSNotification, NSMenu, NSDictionary, NSDate, NSURL;

@protocol NSCopying
- (id)copyWithZone:(void *)z;
@end

@protocol NSFastEnumeration
@end

__attribute__((objc_root_class))
@interface NSObject {
    Class isa;
}
+ (instancetype)alloc;
+ (instancetype)new;
- (instancetype)init;
- (void)dealloc;
+ (Class)class;
- (Class)class;
- (BOOL)isKindOfClass:(Class)c;
- (BOOL)respondsToSelector:(SEL)s;
- (BOOL)isEqual:(id)o;
- (NSString *)description;
@end

@interface NSString : NSObject <NSCopying>
- (NSUInteger)length;
- (const char *)UTF8String;
- (BOOL)isEqualToString:(NSString *)s;
- (unichar)characterAtIndex:(NSUInteger)i;
+ (instancetype)stringWithUTF8String:(const char *)s;
+ (instancetype)stringWithFormat:(NSString *)f, ...;
@end

@interface NSConstantString : NSString
@end

@interface NSArray : NSObject <NSFastEnumeration>
- (NSUInteger)count;
- (id)objectAtIndex:(NSUInteger)i;
- (id)objectAtIndexedSubscript:(NSUInteger)i;
+ (instancetype)arrayWithObjects:(const id *)o count:(NSUInteger)n;
- (BOOL)containsObject:(id)o;
@end

@interface NSDictionary : NSObject
- (id)objectForKey:(id)k;
- (id)objectForKeyedSubscript:(id)k;
@end

@interface NSNumber : NSObject
- (unsigned)unsignedIntValue;
+ (NSNumber *)numberWithInt:(int)i;
+ (NSNumber *)numberWithDouble:(double)d;
@end

@interface NSNotification : NSObject
- (id)object;
- (NSString *)name;
@end

@interface NSResponder : NSObject
- (NSResponder *)nextResponder;
- (void)keyDown:(NSEvent *)e;
- (void)interpretKeyEvents:(NSArray *)l;
@end

@interface NSEvent : NSObject
- (NSUInteger)type;
- (NSUInteger)modifierFlags;
- (double)timestamp;
- (NSWindow *)window;
- (NSPoint)locationInWindow;
- (NSInteger)clickCount;
- (NSInteger)buttonNumber;
- (CGFloat)deltaX;
- (CGFloat)deltaY;
- (CGFloat)scrollingDeltaX;
- (CGFloat)scrollingDeltaY;
- (BOOL)hasPreciseScrollingDeltas;
- (NSUInteger)phase;
- (unsigned short)keyCode;
- (NSString *)characters;
- (NSString *)charactersIgnoringModifiers;
- (BOOL)isARepeat;
+ (NSPoint)mouseLocation;
+ (id)addLocalMonitorForEventsMatchingMask:(NSUInteger)m handler:(NSEvent * (^)(NSEvent *))b;
+ (void)removeMonitor:(id)m;
@end

@interface NSTrackingArea : NSObject
- (instancetype)initWithRect:(NSRect)r options:(NSUInteger)o owner:(id)w userInfo:(NSDictionary *)i;
@end

@interface NSCursor : NSObject
+ (NSCursor *)arrowCursor;
+ (NSCursor *)IBeamCursor;
+ (NSCursor *)pointingHandCursor;
+ (NSCursor *)currentCursor;
- (instancetype)initWithImage:(NSImage *)i hotSpot:(NSPoint)p;
- (void)set;
+ (void)hide;
+ (void)unhide;
@end

@interface NSView : NSResponder
- (instancetype)initWithFrame:(NSRect)r;
- (NSRect)frame;
- (void)setFrame:(NSRect)r;
- (void)setFrameSize:(NSSize)s;
- (NSRect)bounds;
- (void)drawRect:(NSRect)r;
- (void)addSubview:(NSView *)v;
- (void)removeFromSuperview;
- (NSArray *)subviews;
- (NSView *)superview;
- (NSWindow *)window;
- (void)setNeedsDisplay:(BOOL)on;
- (void)setHidden:(BOOL)on;
- (void)setAutoresizingMask:(NSUInteger)m;
- (NSPoint)convertPoint:(NSPoint)p fromView:(NSView *)v;
- (NSPoint)convertPoint:(NSPoint)p toView:(NSView *)v;
- (NSRect)convertRect:(NSRect)p toView:(NSView *)v;
- (NSSize)convertSizeToBacking:(NSSize)s;
- (NSView *)hitTest:(NSPoint)p;
- (void)addTrackingArea:(NSTrackingArea *)a;
- (void)removeTrackingArea:(NSTrackingArea *)a;
- (void)updateTrackingAreas;
- (void)addCursorRect:(NSRect)r cursor:(NSCursor *)c;
- (void)setWantsLayer:(BOOL)on;
- (CALayer *)layer;
- (void)setLayer:(CALayer *)l;
- (BOOL)isFlipped;
- (id)displayLinkWithTarget:(id)t selector:(SEL)s;
- (void)setAlphaValue:(CGFloat)a;
- (void)setTranslatesAutoresizingMaskIntoConstraints:(BOOL)on;
- (NSSize)intrinsicContentSize;
- (id)viewWithTag:(NSInteger)t;
- (void)setTag:(NSInteger)t;
- (void)setToolTip:(NSString *)t;
@end

@interface NSWindow : NSResponder
- (void)invalidateCursorRectsForView:(NSView *)v;
- (instancetype)initWithContentRect:(NSRect)r
                          styleMask:(NSUInteger)m
                            backing:(NSUInteger)b
                              defer:(BOOL)d;
- (void)makeKeyAndOrderFront:(id)s;
- (void)orderOut:(id)s;
- (void)close;
- (void)performClose:(id)s;
- (NSRect)frame;
- (void)setFrame:(NSRect)r display:(BOOL)on;
- (void)setContentSize:(NSSize)s;
- (void)setContentMinSize:(NSSize)s;
- (NSView *)contentView;
- (void)setContentView:(NSView *)v;
- (void)setTitle:(NSString *)t;
- (NSString *)title;
- (void)setDelegate:(id)d;
- (void)setReleasedWhenClosed:(BOOL)on;
- (BOOL)isVisible;
- (BOOL)isKeyWindow;
- (NSUInteger)styleMask;
- (void)toggleFullScreen:(id)s;
- (BOOL)makeFirstResponder:(id)r;
- (id)firstResponder;
- (void)setAcceptsMouseMovedEvents:(BOOL)on;
- (void)setBackgroundColor:(NSColor *)c;
- (NSScreen *)screen;
- (CGFloat)backingScaleFactor;
- (NSRect)convertRectToScreen:(NSRect)r;
- (NSRect)convertRectFromScreen:(NSRect)r;
- (NSPoint)mouseLocationOutsideOfEventStream;
- (NSInteger)windowNumber;
- (void)center;
- (void)beginSheet:(NSWindow *)w completionHandler:(void (^)(NSInteger))b;
- (void)endSheet:(NSWindow *)w returnCode:(NSInteger)c;
+ (NSInteger)windowNumberAtPoint:(NSPoint)p belowWindowWithWindowNumber:(NSInteger)n;
+ (NSRect)contentRectForFrameRect:(NSRect)r styleMask:(NSUInteger)m;
@end

@interface NSPanel : NSWindow
@end

@interface NSApplication : NSResponder
+ (NSApplication *)sharedApplication;
- (void)setDelegate:(id)d;
- (void)run;
- (void)stop:(id)s;
- (void)terminate:(id)s;
- (BOOL)isActive;
- (NSWindow *)keyWindow;
- (NSArray *)windows;
- (NSArray *)orderedWindows;
- (NSEvent *)currentEvent;
- (NSEvent *)nextEventMatchingMask:(NSUInteger)m
                         untilDate:(NSDate *)d
                            inMode:(NSString *)k
                           dequeue:(BOOL)r;
- (void)sendEvent:(NSEvent *)e;
- (BOOL)setActivationPolicy:(NSInteger)p;
- (void)activateIgnoringOtherApps:(BOOL)on;
- (void)setMainMenu:(NSMenu *)m;
- (NSMenu *)mainMenu;
- (BOOL)sendAction:(SEL)a to:(id)t from:(id)f;
- (void)replyToApplicationShouldTerminate:(BOOL)y;
@end

extern NSApplication *NSApp;

int NSApplicationMain(int, const char **);

@interface NSScreen : NSObject
+ (NSArray *)screens;
+ (NSScreen *)mainScreen;
- (NSRect)frame;
- (NSRect)visibleFrame;
- (CGFloat)backingScaleFactor;
- (NSInteger)maximumFramesPerSecond;
- (NSString *)localizedName;
- (NSDictionary *)deviceDescription;
@end

@interface NSColor : NSObject
+ (NSColor *)colorWithRed:(CGFloat)r green:(CGFloat)g blue:(CGFloat)b alpha:(CGFloat)a;
+ (NSColor *)colorWithWhite:(CGFloat)w alpha:(CGFloat)a;
+ (NSColor *)redColor;
+ (NSColor *)whiteColor;
+ (NSColor *)blackColor;
+ (NSColor *)clearColor;
- (void)set;
- (void *)CGColor;
@end

@interface NSFont : NSObject
+ (NSFont *)systemFontOfSize:(CGFloat)s;
+ (NSFont *)boldSystemFontOfSize:(CGFloat)s;
@end

@interface NSBitmapImageRep : NSObject
- (instancetype)initWithBitmapDataPlanes:(unsigned char **)p
                              pixelsWide:(NSInteger)w
                              pixelsHigh:(NSInteger)h
                           bitsPerSample:(NSInteger)b
                         samplesPerPixel:(NSInteger)s
                                hasAlpha:(BOOL)a
                                isPlanar:(BOOL)pl
                          colorSpaceName:(NSString *)n
                            bitmapFormat:(NSUInteger)f
                             bytesPerRow:(NSInteger)r
                            bitsPerPixel:(NSInteger)bp;
- (unsigned char *)bitmapData;
@end

@interface NSImage : NSObject
- (instancetype)initWithSize:(NSSize)s;
- (instancetype)initWithContentsOfFile:(NSString *)f;
- (void)addRepresentation:(id)r;
- (void)drawInRect:(NSRect)r fromRect:(NSRect)f operation:(NSUInteger)o fraction:(CGFloat)a;
+ (NSImage *)imageWithSize:(NSSize)s flipped:(BOOL)f drawingHandler:(BOOL (^)(NSRect))b;
- (NSSize)size;
@end

@interface NSTextView : NSView
- (NSString *)string;
- (void)setString:(NSString *)s;
- (NSRange)selectedRange;
- (void)setSelectedRange:(NSRange)r;
- (NSRange)markedRange;
- (BOOL)hasMarkedText;
- (void)setFieldEditor:(BOOL)on;
- (void)setDelegate:(id)d;
- (void)setFont:(NSFont *)f;
@end

@interface CALayer : NSObject
- (void)setBackgroundColor:(void *)c;
- (void)setCornerRadius:(CGFloat)r;
- (void)setBorderWidth:(CGFloat)w;
- (void)setBorderColor:(void *)c;
- (NSRect)frame;
- (NSRect)bounds;
- (CGFloat)contentsScale;
- (void)setContentsScale:(CGFloat)s;
+ (instancetype)layer;
@end

@interface CADisplayLink : NSObject
- (void)addToRunLoop:(id)r forMode:(NSString *)m;
- (void)invalidate;
- (double)timestamp;
- (double)targetTimestamp;
- (double)duration;
@end

@interface NSPasteboard : NSObject
+ (NSPasteboard *)generalPasteboard;
- (NSInteger)clearContents;
- (BOOL)setString:(NSString *)s forType:(NSString *)t;
- (NSString *)stringForType:(NSString *)t;
- (NSInteger)changeCount;
@end

extern NSString *const NSPasteboardTypeString;
extern NSString *const NSWindowDidResizeNotification;
extern NSString *const NSDefaultRunLoopMode;

extern void NSRectFill(NSRect);
double CACurrentMediaTime(void);
int CGAssociateMouseAndMouseCursorPosition(int);
int CGWarpMouseCursorPosition(NSPoint);
unsigned CGMainDisplayID(void);
NSRect CGDisplayBounds(unsigned);
NSSize CGDisplayScreenSize(unsigned);
_Bool CGEventSourceKeyState(int, unsigned short);
