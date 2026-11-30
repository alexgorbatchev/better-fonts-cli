#import <CoreText/CoreText.h>
#import <Foundation/Foundation.h>
#import <WebKit/WebKit.h>
#import <objc/runtime.h>
#import <stdio.h>
#import <unistd.h>
#import <stdlib.h>
#import <stdarg.h>
#import <string.h>

#ifndef TARGET_FONT_NAME
#define TARGET_FONT_NAME "Maple Mono Normal NF"
#endif

// Exported symbol allowing better-fonts CLI to detect the active font embedded in the dylib
__attribute__((visibility("default")))
const char *better_fonts_injected_font_name = TARGET_FONT_NAME;

// Macro for interposing on macOS
#define DYLD_INTERPOSE(_replacement,_original) \
   __attribute__((used)) static const struct{ const void* replacement; const void* original; } _interpose_##_original \
   __attribute__((section("__DATA,__interpose"))) = { (const void*)(unsigned long)&_replacement, (const void*)(unsigned long)&_original }

static void log_msg(const char *format, ...) {
    const char *debug = getenv("BETTER_FONTS_DEBUG");
    if (!debug || strcmp(debug, "1") != 0) {
        return;
    }
    FILE *f = stderr;
    if (f != NULL) {
        va_list args;
        va_start(args, format);
        fprintf(f, "[PID %d] ", getpid());
        vfprintf(f, format, args);
        fprintf(f, "\n");
        va_end(args);
        fflush(f);
    }
}

static NSString *get_configured_font() {
    const char *envFont = getenv("BETTER_FONTS_NAME");
    if (envFont && strlen(envFont) > 0) {
        NSString *override = [NSString stringWithUTF8String:envFont];
        if (override != nil) return override;
    }
    return [NSString stringWithUTF8String:TARGET_FONT_NAME];
}

// WKWebView text renders in WebKit's out-of-process WebContent helper, which the
// CoreText interposition never reaches. Inject a stylesheet into each web view instead.
static const void *kBetterFontsUserScriptKey = &kBetterFontsUserScriptKey;

static NSString *webkit_font_script() {
    NSString *font = get_configured_font();
    NSString *cssFont = [[font stringByReplacingOccurrencesOfString:@"\\" withString:@"\\\\"]
        stringByReplacingOccurrencesOfString:@"\"" withString:@"\\\""];
    NSString *css = [NSString stringWithFormat:
        @"*:not(i):not(svg):not(svg *):not([class*=\"icon\" i]):not([data-icon]) "
        @"{ font-family: \"%@\", monospace !important; }", cssFont];

    // JSON-encode the stylesheet so the font name cannot break out of the script literal.
    NSData *json = [NSJSONSerialization dataWithJSONObject:@[css] options:0 error:NULL];
    if (json == nil) {
        return nil;
    }
    NSString *cssArray = [[[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding] autorelease];

    // Constructed stylesheets are CSSOM changes, so page CSP style-src rules do not block them.
    return [NSString stringWithFormat:
        @"(function(){var css=%@[0];"
        @"try{var s=new CSSStyleSheet();s.replaceSync(css);"
        @"document.adoptedStyleSheets=document.adoptedStyleSheets.concat([s]);}"
        @"catch(e){var el=document.createElement('style');el.textContent=css;"
        @"(document.head||document.documentElement).appendChild(el);}})();", cssArray];
}

static void install_webkit_font_script(WKWebViewConfiguration *configuration) {
    WKUserContentController *controller = configuration.userContentController;
    if (controller == nil || objc_getAssociatedObject(controller, kBetterFontsUserScriptKey) != nil) {
        return;
    }
    NSString *source = webkit_font_script();
    if (source == nil) {
        return;
    }
    WKUserScript *script = [[[WKUserScript alloc] initWithSource:source
        injectionTime:WKUserScriptInjectionTimeAtDocumentStart
        forMainFrameOnly:NO] autorelease];
    [controller addUserScript:script];
    objc_setAssociatedObject(controller, kBetterFontsUserScriptKey, script, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
    log_msg("Injected WebKit font stylesheet into WKUserContentController %p", controller);
}

static void hook_webkit() {
    SEL selector = @selector(initWithFrame:configuration:);
    Method method = class_getInstanceMethod([WKWebView class], selector);
    if (method == NULL) {
        return;
    }
    typedef id (*WebViewInitFn)(id, SEL, CGRect, WKWebViewConfiguration *);
    WebViewInitFn original = (WebViewInitFn)method_getImplementation(method);
    IMP replacement = imp_implementationWithBlock(^id(id webView, CGRect frame, WKWebViewConfiguration *configuration) {
        if (configuration != nil) {
            install_webkit_font_script(configuration);
        }
        return original(webView, selector, frame, configuration);
    });
    method_setImplementation(method, replacement);
}

__attribute__((constructor))
static void init_fonthook() {
    @autoreleasepool {
        hook_webkit();
    }
    log_msg("--- better-fonts Native CoreText Interposition Hook Loaded ---");
}

// Check if a font family name is one of our targets to override
static BOOL should_override_font(NSString *fontName, CFStringRef *targetFontOut) {
    if (fontName == nil) return NO;
    
    // Protect Apple private system fonts starting with a dot
    if ([fontName hasPrefix:@"."]) {
        return NO;
    }
    
    // Blacklist check to prevent breaking custom icon and emoji fonts
    if ([fontName isEqualToString:@"Apple Color Emoji"] || 
        [fontName containsString:@"Icons"] || 
        [fontName containsString:@"Symbols"] ||
        [fontName containsString:@"FontAwesome"] ||
        [fontName containsString:@"Material"]) {
        return NO;
    }
    
    NSString *baseTarget = get_configured_font();
    NSString *target = baseTarget;
    
    // Check if the requested font style is bold, medium, black, or extra
    if ([fontName containsString:@"Bold"] || 
        [fontName containsString:@"Medium"] || 
        [fontName containsString:@"Heavy"] || 
        [fontName containsString:@"Semibold"] || 
        [fontName containsString:@"Black"] || 
        [fontName containsString:@"Bla"] || 
        [fontName containsString:@"Ext"]) {
        // If Maple Mono, use MapleMonoNormal-NF-Bold or target + "-Bold"
        if ([baseTarget isEqualToString:@"Maple Mono Normal NF"]) {
            target = @"MapleMonoNormal-NF-Bold";
        } else {
            target = [NSString stringWithFormat:@"%@-Bold", baseTarget];
        }
    }
    
    if (targetFontOut != NULL) {
        *targetFontOut = (__bridge CFStringRef)target;
    }
    return YES;
}

// Replacement for CTFontCreateWithName
static CTFontRef my_CTFontCreateWithName(CFStringRef name, CGFloat size, const CGAffineTransform *matrix) {
    if (size <= 0.0) {
        return CTFontCreateWithName(name, size, matrix);
    }
    if (name != NULL) {
        NSString *fontName = (__bridge NSString *)name;
        log_msg("CTFontCreateWithName: %s, size: %.1f", [fontName UTF8String], size);
        
        CFStringRef targetFont = NULL;
        if (should_override_font(fontName, &targetFont)) {
            log_msg("  -> Intercepted Name! Forcing to %s", [(__bridge NSString *)targetFont UTF8String]);
            CTFontRef customFont = CTFontCreateWithName(targetFont, size, matrix);
            if (customFont != NULL) {
                return customFont;
            }
        }
    }
    return CTFontCreateWithName(name, size, matrix);
}

// Replacement for CTFontCreateWithFontDescriptor
static CTFontRef my_CTFontCreateWithFontDescriptor(CTFontDescriptorRef descriptor, CGFloat size, const CGAffineTransform *matrix) {
    if (size <= 0.0) {
        return CTFontCreateWithFontDescriptor(descriptor, size, matrix);
    }
    if (descriptor != NULL) {
        CFTypeRef familyNameRef = CTFontDescriptorCopyAttribute(descriptor, kCTFontFamilyNameAttribute);
        if (familyNameRef != NULL) {
            NSString *fontName = (__bridge NSString *)familyNameRef;
            log_msg("CTFontCreateWithFontDescriptor: %s, size: %.1f", [fontName UTF8String], size);
            
            CFStringRef targetFont = NULL;
            if (should_override_font(fontName, &targetFont)) {
                log_msg("  -> Intercepted Descriptor! Forcing to %s", [(__bridge NSString *)targetFont UTF8String]);
                NSDictionary *attributes = @{
                    (__bridge NSString *)kCTFontNameAttribute: (__bridge NSString *)targetFont,
                    (__bridge NSString *)kCTFontFamilyNameAttribute: get_configured_font()
                };
                CTFontDescriptorRef newDesc = CTFontDescriptorCreateCopyWithAttributes(
                    descriptor, (__bridge CFDictionaryRef)attributes);
                CTFontRef font = NULL;
                if (newDesc != NULL) {
                    font = CTFontCreateWithFontDescriptor(newDesc, size, matrix);
                    CFRelease(newDesc);
                }
                CFRelease(familyNameRef);
                if (font != NULL) {
                    return font;
                }
            } else {
                CFRelease(familyNameRef);
            }
        }
    }
    return CTFontCreateWithFontDescriptor(descriptor, size, matrix);
}

DYLD_INTERPOSE(my_CTFontCreateWithName, CTFontCreateWithName);
DYLD_INTERPOSE(my_CTFontCreateWithFontDescriptor, CTFontCreateWithFontDescriptor);

// Chromium requests system-ui fonts directly through this API rather than by name.
static CTFontRef my_CTFontCreateUIFontForLanguage(CTFontUIFontType type, CGFloat size, CFStringRef language) {
    CTFontRef original = CTFontCreateUIFontForLanguage(type, size, language);
    if (original == NULL) {
        return NULL;
    }

    // Copying the family preserves the resolved default size and symbolic traits.
    CTFontRef replacement = CTFontCreateCopyWithFamily(original, 0, NULL,
        (__bridge CFStringRef)get_configured_font());
    if (replacement == NULL) {
        return original;
    }
    CFRelease(original);
    return replacement;
}

DYLD_INTERPOSE(my_CTFontCreateUIFontForLanguage, CTFontCreateUIFontForLanguage);
