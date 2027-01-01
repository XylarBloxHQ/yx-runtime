#include "foundation.h"

int printf(const char *, ...);

@interface NSLocale (Languages)
+ (NSArray *)preferredLanguages;
+ (NSLocale *)currentLocale;
- (NSString *)localeIdentifier;
- (NSString *)languageCode;
- (NSString *)countryCode;
- (NSString *)decimalSeparator;
@end

@interface NSBundle (Languages)
- (NSArray *)preferredLocalizations;
@end

@interface NSUserDefaults (Languages)
- (id)objectForKey:(NSString *)key;
@end

static const char *joined(NSArray *list) {
    return list ? [[list componentsJoinedByString:@" "] UTF8String] : "none";
}

static const char *shown(NSString *text) {
    return text ? [text UTF8String] : "none";
}

int main(void) {
    @autoreleasepool {
        NSLocale *locale = [NSLocale currentLocale];
        NSUserDefaults *defaults = [NSUserDefaults standardUserDefaults];
        printf("languages: %s\n", joined([NSLocale preferredLanguages]));
        printf("defaults: %s\n", joined([defaults objectForKey:@"AppleLanguages"]));
        printf("locale: %s %s\n", shown([locale localeIdentifier]),
            shown([defaults objectForKey:@"AppleLocale"]));
        printf("parts: %s %s %s\n", shown([locale languageCode]), shown([locale countryCode]),
            shown([locale decimalSeparator]));
        printf("texts: %s\n", joined([[NSBundle mainBundle] preferredLocalizations]));
    }
    return 0;
}
