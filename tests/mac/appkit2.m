#include "appkit.h"

extern NSString *const NSRunLoopCommonModes;

@interface NSObject (Later)
- (void)performSelector:(SEL)s withObject:(id)o afterDelay:(double)d inModes:(NSArray *)m;
@end

@interface NSObject (KVC)
- (void)setValue:(id)v forKey:(NSString *)k;
- (id)valueForKey:(NSString *)k;
@end

@interface NSControl : NSView
- (void)setTarget:(id)t;
- (void)setAction:(SEL)a;
- (NSString *)stringValue;
- (void)setStringValue:(NSString *)s;
- (void)sizeToFit;
- (void)setFont:(NSFont *)f;
- (void)setAlignment:(NSInteger)a;
- (void)setEnabled:(BOOL)on;
@end

@interface NSButton : NSControl
+ (NSButton *)buttonWithTitle:(NSString *)t target:(id)o action:(SEL)a;
+ (NSButton *)checkboxWithTitle:(NSString *)t target:(id)o action:(SEL)a;
+ (NSButton *)buttonWithImage:(NSImage *)i target:(id)o action:(SEL)a;
- (NSInteger)state;
- (void)setKeyEquivalent:(NSString *)k;
- (void)performClick:(id)s;
- (void)setBordered:(BOOL)on;
@end

@interface NSTextField : NSControl
+ (NSTextField *)labelWithString:(NSString *)s;
+ (NSTextField *)wrappingLabelWithString:(NSString *)s;
- (void)setDelegate:(id)d;
- (void)setPlaceholderString:(NSString *)s;
- (void)setTextColor:(NSColor *)c;
- (void)setPreferredMaxLayoutWidth:(CGFloat)w;
@end

@interface NSSecureTextField : NSTextField
@end

@interface NSProgressIndicator : NSView
- (void)setIndeterminate:(BOOL)on;
- (void)setDoubleValue:(double)v;
- (void)setStyle:(NSUInteger)s;
- (void)startAnimation:(id)s;
- (void)stopAnimation:(id)s;
@end

@interface NSBox : NSView
- (void)setBoxType:(NSUInteger)t;
- (void)setFillColor:(NSColor *)c;
- (void)setBorderColor:(NSColor *)c;
- (void)setCornerRadius:(CGFloat)r;
- (NSView *)contentView;
- (void)setContentViewMargins:(NSSize)s;
@end

@interface NSStackView : NSView
- (void)addView:(NSView *)v inGravity:(NSInteger)g;
- (void)setOrientation:(NSInteger)o;
- (void)setSpacing:(CGFloat)s;
- (void)setAlignment:(NSInteger)a;
- (NSArray *)arrangedSubviews;
@end

@interface NSAlert : NSObject
- (NSButton *)addButtonWithTitle:(NSString *)t;
- (NSArray *)buttons;
- (void)setMessageText:(NSString *)t;
- (void)setInformativeText:(NSString *)t;
- (void)setAccessoryView:(NSView *)v;
- (NSInteger)runModal;
- (void)beginSheetModalForWindow:(NSWindow *)w completionHandler:(void (^)(NSInteger))b;
@end

@interface NSMenu : NSObject
- (instancetype)initWithTitle:(NSString *)t;
- (id)addItemWithTitle:(NSString *)t action:(SEL)a keyEquivalent:(NSString *)k;
- (id)itemWithTitle:(NSString *)t;
- (id)itemAtIndex:(NSInteger)i;
- (NSInteger)numberOfItems;
- (NSString *)title;
@end

@interface NSMenuItem : NSObject
- (NSMenu *)submenu;
- (void)setSubmenu:(NSMenu *)m;
- (SEL)action;
- (id)target;
- (NSString *)keyEquivalent;
- (BOOL)isSeparatorItem;
@end

@interface NSAnimationContext : NSObject
+ (void)runAnimationGroup:(void (^)(NSAnimationContext *))b completionHandler:(void (^)(void))d;
- (void)setDuration:(double)s;
@end

@interface UTType : NSObject
+ (UTType *)typeWithFilenameExtension:(NSString *)e;
- (NSString *)identifier;
- (NSString *)preferredMIMEType;
- (BOOL)conformsToType:(UTType *)t;
@end

@interface NSURL : NSObject
+ (NSURL *)fileURLWithPath:(NSString *)p;
+ (NSURL *)URLWithString:(NSString *)s;
@end

@interface NSWorkspace : NSObject
+ (NSWorkspace *)sharedWorkspace;
- (BOOL)openURL:(NSURL *)u;
@end

@interface NSOpenPanel : NSWindow
+ (NSOpenPanel *)openPanel;
- (NSInteger)runModal;
- (NSArray *)URLs;
- (void)setAllowedContentTypes:(NSArray *)l;
@end

extern UTType *const UTTypeImage;
extern UTType *const UTTypePNG;

typedef void *CF;

extern CF const kCGImageSourceCreateThumbnailFromImageAlways;
extern CF const kCGImageSourceThumbnailMaxPixelSize;
extern CF const kCGImagePropertyPixelWidth;
extern CF const kCGImageDestinationLossyCompressionQuality;

CF CGImageSourceCreateWithURL(CF, CF);
unsigned long CGImageSourceGetCount(CF);
CF CGImageSourceCopyPropertiesAtIndex(CF, unsigned long, CF);
CF CGImageSourceCreateImageAtIndex(CF, unsigned long, CF);
CF CGImageSourceCreateThumbnailAtIndex(CF, unsigned long, CF);
CF CGImageDestinationCreateWithURL(CF, CF, unsigned long, CF);
void CGImageDestinationAddImage(CF, CF, CF);
_Bool CGImageDestinationFinalize(CF);
unsigned long CGImageGetWidth(CF);
unsigned long CGImageGetHeight(CF);
void CFRelease(CF);
CF CGColorSpaceCreateDeviceRGB(void);
CF CGBitmapContextCreate(void *, unsigned long, unsigned long, unsigned long, unsigned long, CF,
                         unsigned);
CF CGBitmapContextCreateImage(CF);
void CGContextSetRGBFillColor(CF, double, double, double, double);
void CGContextFillRect(CF, NSRect);
void CGContextDrawImage(CF, NSRect, CF);
unsigned char *CGBitmapContextGetData(CF);

@interface NSDictionary (Make)
+ (instancetype)dictionaryWithObjects:(const id *)o forKeys:(const id *)k count:(NSUInteger)n;
@end

@interface NSBundle : NSObject
+ (NSBundle *)mainBundle;
- (BOOL)loadNibNamed:(NSString *)n owner:(id)o topLevelObjects:(NSArray **)l;
@end

@interface NSAttributedString : NSObject
- (instancetype)initWithString:(NSString *)s;
- (instancetype)initWithString:(NSString *)s attributes:(NSDictionary *)a;
- (NSString *)string;
- (NSUInteger)length;
- (NSDictionary *)attributesAtIndex:(NSUInteger)i effectiveRange:(NSRange *)r;
- (id)attribute:(NSString *)k atIndex:(NSUInteger)i effectiveRange:(NSRange *)r;
- (NSAttributedString *)attributedSubstringFromRange:(NSRange)r;
- (NSSize)size;
- (NSRect)boundingRectWithSize:(NSSize)s options:(NSInteger)o;
- (void)drawInRect:(NSRect)r;
- (BOOL)isEqualToAttributedString:(NSAttributedString *)o;
- (void)enumerateAttribute:(NSString *)k
                   inRange:(NSRange)r
                   options:(NSUInteger)o
                usingBlock:(void (^)(id, NSRange, BOOL *))b;
- (id)mutableCopy;
@end

@interface NSMutableAttributedString : NSAttributedString
- (void)addAttribute:(NSString *)k value:(id)v range:(NSRange)r;
- (void)removeAttribute:(NSString *)k range:(NSRange)r;
- (void)replaceCharactersInRange:(NSRange)r withString:(NSString *)s;
- (void)appendAttributedString:(NSAttributedString *)s;
- (void)setAttributedString:(NSAttributedString *)s;
@end

@interface NSTextView (Text)
- (NSMutableAttributedString *)textStorage;
- (NSFont *)font;
@end

@interface NSString (Draw)
- (NSSize)sizeWithAttributes:(NSDictionary *)a;
- (void)drawAtPoint:(NSPoint)p withAttributes:(NSDictionary *)a;
@end

@interface NSFont (More)
- (CGFloat)pointSize;
- (NSString *)fontName;
@end

@interface NSColor (More)
+ (NSColor *)blueColor;
- (CGFloat)redComponent;
- (CGFloat)blueComponent;
@end

@interface NSControl (More)
- (NSFont *)font;
@end

@interface NSButton (More)
- (NSString *)title;
@end

@interface NSTextField (More)
- (NSColor *)textColor;
@end

@interface NSView (More)
- (BOOL)isHidden;
- (NSArray *)subviews;
@end

@interface NSBox (More)
- (NSColor *)fillColor;
@end

extern NSString *const NSFontAttributeName;
extern NSString *const NSForegroundColorAttributeName;
extern NSString *const NSLinkAttributeName;

static int bad, step, input, clicks, saved, awake, ended;
static NSWindow *win;
static NSTextField *name, *word;
static NSButton *ok, *check;
static char log_[2048];

#define OK(...)                                                   \
    do {                                                          \
        if (!(__VA_ARGS__)) {                                     \
            bad++;                                                \
            printf("FAIL line %d: %s\n", __LINE__, #__VA_ARGS__); \
        }                                                         \
    } while (0)

static void note(const char *s) {
    unsigned long n = strlen(log_);
    snprintf(log_ + n, sizeof log_ - n, "%s ", s);
}

static void say(const char *s) {
    write(input, s, strlen(s));
    write(input, "\n", 1);
}

static void later(double s, void (^b)(void)) {
    dispatch_after(dispatch_time(0, (long long)(s * 1e9)), &_dispatch_main_q, b);
}

static int is(const char *want) {
    int r = !strcmp(log_, want);
    if (!r)
        printf("got  \"%s\"\nwant \"%s\"\n", log_, want);
    log_[0] = 0;
    return r;
}

static void shot(const char *n) {
    if (getenv("SHOT")) {
        char b[400];
        snprintf(b, 400, "grim %s-%s.png", getenv("SHOT"), n);
        system(b);
    }
}

static void click(NSView *v) {
    NSRect r = [v convertRect:[v bounds] toView:nil];
    char b[64];
    snprintf(b, 64, "move %g %g", r.origin.x + r.size.width / 2,
             [[v window] frame].size.height - r.origin.y - r.size.height / 2);
    say(b);
    say("down 1");
    say("up 1");
}

@interface NSLayoutConstraint : NSObject
+ (instancetype)constraintWithItem:(id)a
                         attribute:(NSInteger)ka
                         relatedBy:(NSInteger)how
                            toItem:(id)b
                         attribute:(NSInteger)kb
                        multiplier:(CGFloat)m
                          constant:(CGFloat)c;
- (void)setActive:(BOOL)on;
- (void)setPriority:(float)p;
@end

@interface NSView (Rules)
- (void)setTranslatesAutoresizingMaskIntoConstraints:(BOOL)on;
- (void)layoutSubtreeIfNeeded;
- (NSSize)intrinsicContentSize;
- (void)setContentCompressionResistancePriority:(float)p forOrientation:(NSInteger)o;
@end

@interface NSWindow (Focus)
- (NSResponder *)firstResponder;
- (BOOL)makeFirstResponder:(NSResponder *)r;
@end

@interface NSButton (Tint)
- (void)setContentTintColor:(NSColor *)c;
@end

@interface NSBitmapImageRep (Snapshot)
- (instancetype)initWithCGImage:(CF)i;
- (CF)CGImage;
@end

@interface NSImage (Template)
- (instancetype)initWithCGImage:(CF)i size:(NSSize)z;
- (instancetype)initWithSize:(NSSize)z;
- (void)setTemplate:(BOOL)on;
- (void)lockFocus;
- (void)unlockFocus;
- (CF)CGImageForProposedRect:(NSRect *)r context:(id)c hints:(id)h;
@end

@interface NSURLRequest : NSObject
+ (instancetype)requestWithURL:(NSURL *)u;
@end

@interface WebView : NSView
- (id)loadRequest:(NSURLRequest *)r;
@end

id objc_getClass(const char *);
long read(int, void *, unsigned long);
int close(int);
int unlink(const char *);

enum { LEFT = 1, RIGHT, TOP, BOTTOM, WIDTH = 7, HEIGHT, MIDX, MIDY };

static void tie(id a, int ka, int how, id b, int kb, double m, double c, float p) {
    NSLayoutConstraint *r = [NSLayoutConstraint constraintWithItem:a
                                                         attribute:ka
                                                         relatedBy:how
                                                            toItem:b
                                                         attribute:kb
                                                        multiplier:m
                                                          constant:c];
    [r setPriority:p];
    [r setActive:YES];
}

static int at(NSView *v, double x, double y, double w, double h) {
    NSRect r = [v frame];
    double d[4] = {r.origin.x - x, r.origin.y - y, r.size.width - w, r.size.height - h};
    for (int i = 0; i < 4; i++)
        if (d[i] > 0.02 || d[i] < -0.02) {
            printf("is at %g,%g %gx%g and not at %g,%g %gx%g\n", r.origin.x, r.origin.y,
                   r.size.width, r.size.height, x, y, w, h);
            return 0;
        }
    return 1;
}

static id in(NSView *up, NSView *v) {
    [v setTranslatesAutoresizingMaskIntoConstraints:NO];
    [up addSubview:v];
    return v;
}

static void rules(void) {
    NSView *o = [[NSView alloc] initWithFrame:R(0, 0, 400, 100)],
           *c = in(o, [[NSView alloc] initWithFrame:R(0, 0, 0, 0)]);
    NSTextField *a = in(o, [NSTextField labelWithString:@"Short"]),
                *b = in(o,
                        [NSTextField
                            labelWithString:@"A much longer text than there is room for beside the "
                                            @"short one, so this is the one that has to give way"]);
    NSSize z = [a intrinsicContentSize];

    tie(a, LEFT, 0, o, LEFT, 1, 10, 1000);
    tie(a, TOP, 0, o, TOP, 1, 5, 1000);
    tie(b, LEFT, 0, a, RIGHT, 1, 8, 1000);
    tie(b, RIGHT, -1, o, RIGHT, 1, -10, 1000);
    tie(b, MIDY, 0, a, MIDY, 1, 0, 1000);
    [b setContentCompressionResistancePriority:700 forOrientation:0];

    tie(c, WIDTH, 0, o, WIDTH, 0.5, 0, 1000);
    tie(c, RIGHT, 0, o, RIGHT, 1, 0, 1000);
    tie(c, BOTTOM, 0, o, BOTTOM, 1, 0, 1000);
    tie(c, HEIGHT, 1, nil, 0, 1, 20, 1000);
    tie(c, HEIGHT, 0, nil, 0, 1, 12, 500);
    tie(c, HEIGHT, 0, nil, 0, 1, 70, 400);
    [o layoutSubtreeIfNeeded];
    double x = 10 + z.width + 8;
    OK(z.width > 20 && at(a, 10, 95 - z.height, z.width, z.height) &&
       at(b, x, 95 - z.height, 390 - x, z.height) && at(c, 200, 0, 200, 20));

    [a setContentCompressionResistancePriority:1 forOrientation:0];
    [o layoutSubtreeIfNeeded];
    OK([a frame].size.width < 1 && [b frame].origin.x < 20);
}

static void tint(void) {
    CF s = CGColorSpaceCreateDeviceRGB(), i = CGBitmapContextCreate(0, 16, 16, 8, 64, s, 1);
    CGContextSetRGBFillColor(i, 1, 1, 1, 1);
    CGContextFillRect(i, R(0, 0, 16, 16));
    NSImage *p = [[NSImage alloc] initWithCGImage:CGBitmapContextCreateImage(i)
                                             size:(NSSize){16, 16}];
    NSButton *k = [NSButton buttonWithImage:p target:nil action:0];
    [k setBordered:NO];
    [k setFrame:R(0, 0, 16, 16)];
    [k setContentTintColor:[NSColor redColor]];
    for (int t = 0; t < 2; t++) {
        NSImage *d = [[NSImage alloc] initWithSize:(NSSize){16, 16}];
        [p setTemplate:t];
        [d lockFocus];
        [k drawRect:[k bounds]];
        [d unlockFocus];
        CF o = CGBitmapContextCreate(0, 16, 16, 8, 64, s, 1);
        CGContextDrawImage(o, R(0, 0, 16, 16), [d CGImageForProposedRect:0 context:nil hints:nil]);
        unsigned char *b = CGBitmapContextGetData(o) + 8 * 64 + 8 * 4;
        OK(b[0] == 255 && b[1] == (t ? 0 : 255) && b[2] == (t ? 0 : 255) && b[3] == 255);
    }
}

@interface Sheet : NSView {
@public
    NSBox *box;
    NSStackView *bar;
    NSView *page;
    WebView *web;
    NSButton *x;
}
@end

@implementation Sheet

- (instancetype)initWithFrame:(NSRect)r {
    self = [super initWithFrame:r];
    NSRect no = R(0, 0, 0, 0);
    box = in(self, [[NSBox alloc] initWithFrame:no]);
    [box setBoxType:4];
    bar = in(box, [[NSStackView alloc] initWithFrame:no]);
    page = in(self, [[NSView alloc] initWithFrame:no]);
    web = in(page, [[objc_getClass("WKWebView") alloc] initWithFrame:no]);
    x = [NSButton buttonWithTitle:@"x" target:self action:@selector(closeButtonAction:)];
    [x setTranslatesAutoresizingMaskIntoConstraints:NO];
    [bar addView:x inGravity:1];
    [bar addView:[NSTextField labelWithString:@"Servers"] inGravity:2];
    tie(x, WIDTH, 0, nil, 0, 1, 36, 1000);
    tie(x, HEIGHT, 0, nil, 0, 1, 36, 1000);
    tie(bar, MIDX, 0, self, MIDX, 1, 0, 1000);
    tie(bar, WIDTH, 0, nil, 0, 1, 300, 1000);
    tie(bar, HEIGHT, 0, nil, 0, 1, 48, 1000);
    tie(page, TOP, 0, bar, BOTTOM, 1, 0, 1000);
    tie(page, MIDX, 0, self, MIDX, 1, 0, 1000);
    tie(page, MIDY, 0, self, MIDY, 1, 24, 1000);
    tie(page, WIDTH, 0, nil, 0, 1, 300, 1000);
    tie(page, HEIGHT, 0, nil, 0, 1, 200, 1000);
    for (int k = LEFT; k <= BOTTOM; k++) {
        tie(box, k, 0, bar, k, 1, 0, 1000);
        tie(web, k, 0, page, k, 1, 0, 1000);
    }
    return self;
}

- (void)closeButtonAction:(id)s {
    [self removeFromSuperview];
    note("closed");
}

- (void)check {
    NSSize z = [self bounds].size;
    double l = (z.width - 300) / 2, b = (z.height - 248) / 2;
    OK(at(box, l, b + 200, 300, 48) && at(bar, 0, 0, 300, 48) && at(page, l, b, 300, 200) &&
       at(web, 0, 0, 300, 200));
    NSSize k = [x frame].size;
    OK(k.width == 36 && k.height == 36);
}

@end

static Sheet *sheet;

@interface NSControl (Edit)
- (id)currentEditor;
@end

static void web(const char *u) {
    sheet = [[Sheet alloc] initWithFrame:R(0, 0, 480, 360)];
    [[win contentView] addSubview:sheet];
    [sheet->web
        loadRequest:[NSURLRequest
                        requestWithURL:[NSURL URLWithString:[NSString stringWithUTF8String:u]]]];
}

static int opened(const char *want) {
    static char b[1000];
    int f = open(getenv("OPENED"), 0);
    long n = f < 0 ? 0 : read(f, b, 999);
    b[n > 0 ? n : 0] = 0;
    if (f >= 0)
        close(f);
    int r = !strcmp(b, want);
    if (!r)
        printf("opened \"%s\" and not \"%s\"\n", b, want);
    return r;
}

@interface NibView : NSView {
@public
    int moves;
}
@end

@implementation NibView

- (void)awakeFromNib {
    awake++;
}

- (void)drawRect:(NSRect)r {
    [[NSColor redColor] set];
    NSRectFill([self bounds]);
}

@end

@interface Knob : NSButton
@end

@implementation Knob
@end

static int extras;

@interface Extra : NSObject
@end

@implementation Extra

- (void)awakeFromNib {
    extras++;
}

@end

@interface Words : NSView
@end

@implementation Words

- (void)drawRect:(NSRect)r {
    [[NSColor whiteColor] set];
    NSRectFill([self bounds]);
    NSDictionary *a = @{
        NSFontAttributeName : [NSFont boldSystemFontOfSize:20],
        NSForegroundColorAttributeName : [NSColor blueColor]
    };
    [@"Blau und fett" drawAtPoint:(NSPoint){10, 70} withAttributes:a];
    [[[NSAttributedString alloc]
        initWithString:@"Rot, und über zwei Zeilen lang"
            attributes:@{NSForegroundColorAttributeName : [NSColor redColor]}]
        drawInRect:R(10, 10, 110, 50)];
}

@end

@interface Boss : NSResponder {
@public
    NSWindow *window, *panel;
    NSView *mainView;
    NSTextField *label;
}
@end

static Boss *boss;

@implementation Boss

- (void)setWindow:(NSWindow *)w {
    window = w;
}

- (void)setMainView:(NSView *)v {
    mainView = v;
}

- (void)awakeFromNib {
    awake++;
    boss = self;
}

- (void)pressed:(id)s {
    clicks++;
    note("pressed");
}

- (void)save:(id)s {
    saved++;
    note("save");
}

- (void)controlTextDidChange:(NSNotification *)n {
    note("typed");
}

- (void)controlTextDidEndEditing:(NSNotification *)n {
    note("done");
}

- (void)pictures {
    CF rgb = CGColorSpaceCreateDeviceRGB(), c = CGBitmapContextCreate(0, 200, 100, 8, 800, rgb, 1);
    CGContextSetRGBFillColor(c, 1, 0, 0, 1);
    CGContextFillRect(c, R(0, 0, 200, 100));
    CGContextSetRGBFillColor(c, 0, 0, 1, 1);
    CGContextFillRect(c, R(100, 0, 100, 100));
    CF im = CGBitmapContextCreateImage(c);
    char p[300];
    for (int k = 0; k < 2; k++) {
        snprintf(p, 300, "%s.%s", getenv("YX_TEST_INPUT"), k ? "jpg" : "png");
        NSURL *u = [NSURL fileURLWithPath:[NSString stringWithUTF8String:p]];
        id q[] = {[NSNumber numberWithDouble:0.9]},
           qk[] = {(__bridge id)kCGImageDestinationLossyCompressionQuality};
        NSDictionary *qd = [NSDictionary dictionaryWithObjects:q forKeys:qk count:1];
        CF d = CGImageDestinationCreateWithURL(
            (__bridge CF)u, (__bridge CF)(k ? @"public.jpeg" : @"public.png"), 1, 0);
        CGImageDestinationAddImage(d, im, (__bridge CF)qd);
        OK(CGImageDestinationFinalize(d));
        CFRelease(d);
        CF s = CGImageSourceCreateWithURL((__bridge CF)u, 0);
        OK(s && CGImageSourceGetCount(s) == 1);
        NSDictionary *i = (__bridge id)CGImageSourceCopyPropertiesAtIndex(s, 0, 0);
        OK([[i objectForKey:(__bridge id)kCGImagePropertyPixelWidth] unsignedIntValue] == 200);
        id o[] = {[NSNumber numberWithInt:1], [NSNumber numberWithInt:50]},
           ok_[] = {(__bridge id)kCGImageSourceCreateThumbnailFromImageAlways,
                    (__bridge id)kCGImageSourceThumbnailMaxPixelSize};
        NSDictionary *od = [NSDictionary dictionaryWithObjects:o forKeys:ok_ count:2];
        CF t = CGImageSourceCreateThumbnailAtIndex(s, 0, (__bridge CF)od);
        OK(t && CGImageGetWidth(t) == 50 && CGImageGetHeight(t) == 25);
        CF full = CGImageSourceCreateImageAtIndex(s, 0, 0);
        CFRelease(s);
        NSBitmapImageRep *rep = [[NSBitmapImageRep alloc] initWithCGImage:full];
        CFRelease(full);
        CF snapshot = [rep CGImage];
        OK(CGImageGetWidth(snapshot) == 200);
        unsigned char *pixels = [rep bitmapData];
        for (int j = 0; j < 200 * 100; j++)
            pixels[4 * j] = 0;
        rep = nil;
        CF c2 = CGBitmapContextCreate(0, 50, 25, 8, 200, rgb, 1);
        CGContextDrawImage(c2, R(0, 0, 50, 25), snapshot);
        OK(CGBitmapContextGetData(c2)[12 * 200 + 10 * 4] > 245);
        CGContextDrawImage(c2, R(0, 0, 50, 25), t);
        unsigned char *b = CGBitmapContextGetData(c2) + 12 * 200;
        OK(b[10 * 4] > 245 && b[10 * 4 + 2] < 10 && b[40 * 4] < 10 && b[40 * 4 + 2] > 245);
        CFRelease(t);
        CFRelease(c2);
    }

    OK(!CGImageSourceCreateWithURL((__bridge CF)[NSURL fileURLWithPath:@"/nonexistent"], 0));
}

- (void)files {
    NSArray *top = nil;
    int was = awake;
    OK([[NSBundle mainBundle] loadNibNamed:@"Panel" owner:self topLevelObjects:&top]);
    OK([top count] == 2 && [top containsObject:panel]);
    OK(awake == was + 2 && extras == 1);
    OK([panel isKindOfClass:[NSPanel class]] && [[panel title] isEqualToString:@"Tafel"] &&
       ![panel isVisible]);
    NSArray *v = [[panel contentView] subviews];
    OK([v count] == 4 && [v objectAtIndex:0] == label);
    if ([v count] != 4)
        return;
    OK([[label stringValue] isEqualToString:@"Aus der zweiten Datei"]);
    OK([[label font] pointSize] == 17);
    OK([[[label font] fontName] isEqualToString:@"Helvetica-Bold"]);
    OK([[label textColor] redComponent] == 1 && [[label textColor] blueComponent] == 0);
    Knob *k = [v objectAtIndex:1];
    OK([k isKindOfClass:[Knob class]] && [[k title] isEqualToString:@"Los"] &&
       [k frame].size.width == 120);
    int c = clicks;
    [k performClick:nil];
    OK(clicks == c + 1);
    log_[0] = 0;
    NSBox *b = [v objectAtIndex:2];
    OK([[b fillColor] blueComponent] == 1 && [[[b contentView] subviews] count] == 1 &&
       [[[[b contentView] subviews] objectAtIndex:0] isKindOfClass:[NibView class]]);
    OK([[v objectAtIndex:3] isHidden] && ![k isHidden]);
    OK(![[NSBundle mainBundle] loadNibNamed:@"Missing" owner:self topLevelObjects:0]);
}

- (void)words {
    NSString *F = NSFontAttributeName, *C = NSForegroundColorAttributeName;
    NSFont *f = [NSFont systemFontOfSize:12], *g = [NSFont boldSystemFontOfSize:24];
    NSColor *red = [NSColor redColor];
    NSMutableAttributedString *t =
        [[NSMutableAttributedString alloc] initWithString:@"Grüße an alle" attributes:@{F : f}];
    NSRange r;
    [t addAttribute:C value:red range:(NSRange){0, 5}];
    OK([t attribute:C atIndex:2 effectiveRange:&r] == red && r.location == 0 && r.length == 5);
    OK(![t attribute:C atIndex:5 effectiveRange:&r] && r.location == 5 && r.length == 8);
    OK([t attribute:F atIndex:7 effectiveRange:&r] == f && r.location == 0 && r.length == 13);
    OK([[[t attributesAtIndex:1 effectiveRange:&r] objectForKey:F] isKindOfClass:[NSFont class]] &&
       r.length == 5);
    NSAttributedString *p = [t attributedSubstringFromRange:(NSRange){3, 5}];
    OK([[p string] isEqualToString:@"ße an"] &&
       [p attribute:C atIndex:1 effectiveRange:&r] == red && r.length == 2 &&
       ![p attribute:C atIndex:2 effectiveRange:0]);

    [t replaceCharactersInRange:(NSRange){0, 5} withString:@"Hallo du"];
    OK([[t string] isEqualToString:@"Hallo du an alle"] &&
       [t attribute:C atIndex:7 effectiveRange:&r] == red && r.length == 8);
    [t appendAttributedString:[[NSAttributedString alloc]
                                  initWithString:@"!"
                                      attributes:@{NSLinkAttributeName : @"x"}]];
    OK([t length] == 17 && [t attribute:NSLinkAttributeName atIndex:16 effectiveRange:&r] &&
       r.length == 1 && ![t attribute:F atIndex:16 effectiveRange:0]);
    __block int n = 0, reds = 0;
    [t enumerateAttribute:C
                  inRange:(NSRange){2, 12}
                  options:0
               usingBlock:^(id v, NSRange r, BOOL *stop) {
                   n++;
                   reds += v ? (int)r.length : 0;
               }];
    OK(n == 2 && reds == 6);
    NSMutableAttributedString *q = [t mutableCopy];
    OK([q isEqualToAttributedString:t]);
    [q removeAttribute:C range:(NSRange){0, [q length]}];
    OK(![q attribute:C atIndex:0 effectiveRange:0] &&
       [t attribute:C atIndex:0 effectiveRange:0] == red && ![q isEqualToAttributedString:t]);
    int caught = 0;
    @try {
        [t attributesAtIndex:99 effectiveRange:0];
    } @catch (id e) {
        caught = 1;
    }
    OK(caught);
    NSSize a = [@"Breite" sizeWithAttributes:@{F : f}], b = [@"Breite" sizeWithAttributes:@{F : g}];
    OK(a.width > 20 && b.width > a.width * 1.8 && b.height > a.height * 1.7);
    NSAttributedString *l =
        [[NSAttributedString alloc] initWithString:@"Ein Satz, der nicht in eine Zeile passt"
                                        attributes:@{F : f}];
    NSSize one = [l size], many = [l boundingRectWithSize:(NSSize){100, 1000} options:1].size;
    OK(many.width <= 100 && many.height > one.height * 1.9 && one.width > 150);
    NSTextView *v = [[NSTextView alloc] initWithFrame:R(0, 0, 200, 100)];
    [v setString:@"alt"];
    OK([[[v textStorage] string] isEqualToString:@"alt"]);
    [[v textStorage] setAttributedString:[[NSAttributedString alloc] initWithString:@"neu"
                                                                         attributes:@{F : g}]];
    OK([[v string] isEqualToString:@"neu"] && [[v font] pointSize] == 24);
    [[v textStorage] replaceCharactersInRange:(NSRange){1, 2} withString:@"ah"];
    OK([[v string] isEqualToString:@"nah"]);
}

- (void)applicationDidFinishLaunching:(NSNotification *)n {
    OK(awake == 2 && window && mainView && [mainView window] == window &&
       [mainView isKindOfClass:[NibView class]] &&
       [[window title] isEqualToString:@"Aus der Datei"]);
    OK([window frame].size.width == 500 && [mainView frame].size.height == 300);
    NSMenu *m = [NSApp mainMenu];
    OK([m numberOfItems] == 1);
    NSMenuItem *f = [[(NSMenuItem *)[m itemAtIndex:0] submenu] itemWithTitle:@"Save"];
    OK(f && [f target] == self && [f action] == @selector(save:) &&
       [[f keyEquivalent] isEqualToString:@"s"]);
    [self files];
    [self words];
    [self pictures];
    UTType *t = [UTType typeWithFilenameExtension:@"PNG"];
    OK(t == UTTypePNG && [t conformsToType:UTTypeImage] &&
       [[t preferredMIMEType] isEqualToString:@"image/png"]);
    OK([[NSWorkspace sharedWorkspace] openURL:[NSURL URLWithString:@"https://example.com/a?b=c"]]);
    win = [[NSWindow alloc] initWithContentRect:R(0, 0, 640, 480) styleMask:15 backing:2 defer:NO];
    [win setReleasedWhenClosed:NO];
    NSView *c = [win contentView];
    name = [[NSTextField alloc] initWithFrame:R(20, 430, 200, 24)];
    [name setPlaceholderString:@"Name"];
    [name setDelegate:self];
    word = [[NSSecureTextField alloc] initWithFrame:R(240, 430, 200, 24)];
    [c addSubview:name];
    [c addSubview:word];
    ok = [NSButton buttonWithTitle:@"Weiter" target:self action:@selector(pressed:)];
    [ok setKeyEquivalent:@"\r"];
    [ok setFrame:R(20, 380, 100, 28)];
    check = [NSButton checkboxWithTitle:@"Merken" target:nil action:0];
    [check setFrame:R(140, 380, 120, 28)];
    [c addSubview:ok];
    [c addSubview:check];
    NSButton *no = [NSButton buttonWithTitle:@"Aus" target:nil action:0];
    [no setEnabled:NO];
    [no setFrame:R(280, 380, 100, 28)];
    [c addSubview:no];
    NSTextField *l =
        [NSTextField wrappingLabelWithString:@"Ein längerer Text, der über mehrere Zeilen läuft, "
                                             @"weil das Feld dafür zu schmal ist."];
    [l setFrame:R(20, 310, 240, 60)];
    [c addSubview:l];
    NSProgressIndicator *b = [[NSProgressIndicator alloc] initWithFrame:R(20, 280, 300, 20)];
    [b setIndeterminate:NO];
    [b setDoubleValue:40];
    [c addSubview:b];
    NSProgressIndicator *w = [[NSProgressIndicator alloc] initWithFrame:R(340, 270, 32, 32)];
    [w setStyle:1];
    [w startAnimation:nil];
    [c addSubview:w];
    NSBox *x = [[NSBox alloc] initWithFrame:R(20, 20, 300, 230)];
    [x setBoxType:4];
    [x setFillColor:[NSColor colorWithRed:0.8 green:0.9 blue:1 alpha:1]];
    [x setBorderColor:[NSColor blackColor]];
    [x setCornerRadius:10];
    [c addSubview:x];
    NSStackView *s = [[NSStackView alloc] initWithFrame:[[x contentView] bounds]];
    [s setAutoresizingMask:18];
    [s setOrientation:1];
    [s setSpacing:6];
    [s setAlignment:5];
    [[x contentView] addSubview:s];
    for (int i = 0; i < 3; i++)
        [s addView:[NSTextField labelWithString:[NSString stringWithFormat:@"Zeile %d", i + 1]]
            inGravity:1];
    [s addView:[NSButton buttonWithTitle:@"Unten" target:nil action:0] inGravity:3];
    OK([[s arrangedSubviews] count] == 4);
    [c addSubview:[[Words alloc] initWithFrame:R(400, 40, 200, 110)]];
    [win makeKeyAndOrderFront:nil];
    later(0.3, ^{ [self next]; });
}

- (void)escape {
    shot("3");
    say("key 1");
}

- (void)next {
    printf("step %d\n", step);
    fflush(0);
    switch (step++) {
    case 0: {
        shot("1");
        click(name);
        say("key 35");
        say("key 23");
        later(0.3, ^{ [self next]; });
        break;
    }
    case 1: {
        OK([[name stringValue] isEqualToString:@"hi"]);
        OK(is("typed typed "));
        say("key 15");
        say("key 38");
        say("key 24");
        later(0.3, ^{ [self next]; });
        break;
    }
    case 2: {
        OK([[word stringValue] isEqualToString:@"lo"]);
        OK(is("done "));
        shot("2");
        say("key 28");
        later(0.3, ^{ [self next]; });
        break;
    }
    case 3: {
        OK(is("pressed "));
        click(ok);
        click(check);
        later(0.3, ^{ [self next]; });
        break;
    }
    case 4: {
        OK(is("pressed "));
        OK([check state] == 1);
        say("press 125");
        say("key 31");
        say("release 125");
        later(0.3, ^{ [self next]; });
        break;
    }
    case 5: {
        OK(is("save "));
        NSAlert *a = [NSAlert new];
        [a setMessageText:@"Wirklich löschen?"];
        [a setInformativeText:@"Das lässt sich nicht rückgängig machen. Der Text ist lang genug, "
                              @"um umzubrechen, denn er hat zwei Sätze."];
        [a addButtonWithTitle:@"Löschen"];
        [a addButtonWithTitle:@"Cancel"];
        [self performSelector:@selector(escape)
                   withObject:nil
                   afterDelay:0.3
                      inModes:@[ NSRunLoopCommonModes ]];
        long r = [a runModal];
        OK(r == 1001);
        [NSAnimationContext
            runAnimationGroup:^(NSAnimationContext *c) { [c setDuration:0.05]; }
            completionHandler:^{ ended++; }];
        OK(!ended);
        a = [NSAlert new];
        [a setMessageText:@"Blatt"];
        [a beginSheetModalForWindow:win
                  completionHandler:^(NSInteger c) {
                      OK(c == 1000);
                      note("sheet");
                  }];
        later(0.3, ^{
            shot("4");
            say("key 28");
            later(0.2, ^{ [self next]; });
        });

        break;
    }
    case 6: {
        OK(is("sheet "));
        OK(ended == 1);
        NSOpenPanel *f = [NSOpenPanel openPanel];
        [f setAllowedContentTypes:@[ UTTypePNG ]];
        OK([f runModal] == 0 && [[f URLs] count] == 0);
        rules();
        tint();
        unlink(getenv("OPENED"));
        [win makeFirstResponder:name];
        OK([win firstResponder] != (id)win);
        web("https://example.org/servers?key=1");
        later(0.5, ^{ [self next]; });
        break;
    }

    case 7: {
        shot("5");
        [sheet check];
        OK(opened("https://example.org/servers?key=1\n"));
        OK([[sheet->web subviews] count] == 4);
        OK([win firstResponder] == sheet->web);
        say("key 1");
        later(0.3, ^{ [self next]; });
        break;
    }
    case 8: {
        OK(is("done closed "));
        OK(![sheet superview]);
        OK([name currentEditor] && [win firstResponder] == [name currentEditor]);
        web("https://example.org/captcha?key=2");
        later(0.5, ^{ [self next]; });
        break;
    }

    case 9: {
        [sheet check];
        OK(opened("https://example.org/servers?key=1\n"));
        click(sheet->x);
        later(0.3, ^{ [self next]; });
        break;
    }
    case 10: {
        OK(is("done closed "));
        printf(bad ? "appkit2: %d problems\n" : "appkit2 ok\n", bad);
        fflush(0);
        [NSApp terminate:nil];
        break;
    }
    }
}

@end

int main(int n, const char **a) {
    const char *p = getenv("YX_TEST_INPUT");
    input = p ? open(p, 2) : -1;
    return NSApplicationMain(n, a);
}
