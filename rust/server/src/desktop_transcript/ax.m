// Read-only macOS accessibility adapter. No focus, actions, input, screen
// capture, scripting, browser profile access or modifications to AX state.
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <dlfcn.h>
#import <stdbool.h>

static CFStringRef targetKey(void) {
    CFStringRef const *key = dlsym(RTLD_DEFAULT, "kAXTrustedCheckOptionTargetBundleIdentifier");
    return key ? *key : NULL;
}

bool cn_panel_can_scope(void) { return targetKey() != NULL; }

bool cn_panel_authorized(const char *bundle, bool prompt) {
    @autoreleasepool {
        // Use the targeted API even when built against an older SDK. Older
        // systems may use existing access, but must not prompt for global access.
        CFStringRef key = targetKey();
        if (!key) return AXIsProcessTrusted();
        NSDictionary *options = @{(__bridge NSString *)key: @(bundle),
            (__bridge NSString *)kAXTrustedCheckOptionPrompt: @(prompt)};
        return AXIsProcessTrustedWithOptions((__bridge CFDictionaryRef)options);
    }
}

static id attr(id element, NSString *name) {
    CFTypeRef value = NULL;
    AXError error = AXUIElementCopyAttributeValue((__bridge AXUIElementRef)element,
                                                 (__bridge CFStringRef)name, &value);
    return error == kAXErrorSuccess ? CFBridgingRelease(value) : nil;
}

static NSString *text(id value) {
    return [value isKindOfClass:NSString.class] ? value : @"";
}

static NSArray *list(id value) {
    return [value isKindOfClass:NSArray.class] ? value : @[];
}

static NSString *address(id doc) {
    id url = attr(doc, @"AXURL");
    return [url isKindOfClass:NSURL.class] ? [url absoluteString] : text(url);
}

static bool matches(NSString *raw, NSString *video) {
    NSURLComponents *url = [NSURLComponents componentsWithString:raw];
    if (![url.scheme.lowercaseString isEqual:@"https"] || url.user || url.password || url.port ||
        !([url.host.lowercaseString isEqual:@"www.youtube.com"] || [url.host.lowercaseString isEqual:@"youtube.com"]) ||
        ![url.path isEqual:@"/watch"]) return false;
    bool found = false;
    for (NSURLQueryItem *part in url.queryItems) {
        if (![part.name isEqual:@"v"]) continue;
        if (found || ![part.value isEqual:video]) return false;
        found = true;
    }
    return found;
}

// Only ask for structure until reaching the outer document. Do not enter a
// nonmatching document, its embeds, or the browser's toolbar and tab list.
static id document(id node, NSString *video, int depth, int *budget, double deadline) {
    if (--*budget < 0 || depth > 24 || NSProcessInfo.processInfo.systemUptime >= deadline) return nil;
    NSString *role = text(attr(node, @"AXRole"));
    if ([role isEqual:@"AXWebArea"]) return matches(address(node), video) ? node : nil;
    if ([role isEqual:@"AXToolbar"] || [role isEqual:@"AXTabGroup"] ||
        [role isEqual:@"AXMenuBar"] || [role isEqual:@"AXTextField"]) return nil;
    for (id child in list(attr(node, @"AXChildren"))) {
        id doc = document(child, video, depth + 1, budget, deadline);
        if (doc) return doc;
        if (*budget < 0) break;
    }
    return nil;
}

static NSArray *structure(id node) {
    CFArrayRef values = NULL;
    NSArray *names = @[@"AXRole", @"AXDOMClassList", @"AXChildren"];
    AXError error = AXUIElementCopyMultipleAttributeValues((__bridge AXUIElementRef)node,
                            (__bridge CFArrayRef)names, 0, &values);
    return error == kAXErrorSuccess ? CFBridgingRelease(values) : nil;
}

// Only call for recognized time controls and transcript descendants.
static NSString *contents(id node, int depth, double deadline) {
    if (depth > 7 || NSProcessInfo.processInfo.systemUptime >= deadline) return nil;
    NSString *role = text(attr(node, @"AXRole"));
    if ([role isEqual:@"AXStaticText"]) {
        NSString *value = text(attr(node, @"AXValue"));
        return value.length ? value : text(attr(node, @"AXDescription"));
    }
    if ([role isEqual:@"AXWebArea"] || [role isEqual:@"AXTextField"] ||
        [role isEqual:@"AXTextArea"]) return nil;
    NSMutableArray *parts = [NSMutableArray array];
    for (id child in list(attr(node, @"AXChildren"))) {
        NSString *part = contents(child, depth + 1, deadline);
        if (part.length) [parts addObject:part];
    }
    if (parts.count) return [parts componentsJoinedByString:@" "];
    NSString *label = text(attr(node, @"AXDescription"));
    return label.length ? label : text(attr(node, @"AXTitle"));
}

static bool emptyFilter(id input) {
    id count = attr(input, @"AXNumberOfCharacters");
    return [count isKindOfClass:NSNumber.class] && [count integerValue] == 0;
}

@interface CNTranscript : NSObject
@property(nonatomic) double deadline;
@property(nonatomic) NSInteger remaining;
@property(nonatomic, strong) NSMutableArray *rows, *markers, *clocks, *durations, *filters;
@end

@implementation CNTranscript
- (bool)visit:(id)node depth:(int)depth inSearch:(bool)search {
    if (--_remaining < 0 || depth > 80 || NSProcessInfo.processInfo.systemUptime >= _deadline) return false;
    NSArray *info = structure(node);
    if (info.count != 3) return false;
    NSString *role = text(info[0]);
    if (depth && [role isEqual:@"AXWebArea"]) return true;
    NSArray *classes = list(info[1]);
    NSArray *children = list(info[2]);
    if ([classes containsObject:@"ytSearchInputViewModelForm"]) search = true;
    if ([classes containsObject:@"ytStandardsTextareaShapeTextarea"] ||
        (search && ([role isEqual:@"AXTextArea"] || [role isEqual:@"AXTextField"]))) {
        if (!emptyFilter(node)) return false;
        [_filters addObject:node];
        return true;
    }
    if ([classes containsObject:@"ytp-time-contents"] || [classes containsObject:@"ytp-time-duration"]) {
        NSString *stamp = contents(node, 0, _deadline);
        if (stamp.length) {
            if ([classes containsObject:@"ytp-time-contents"]) [_clocks addObject:stamp];
            else [_durations addObject:stamp];
        }
    }
    // Chromium on macOS flattens a row into one accessible button. Chapter
    // headings use this class too, so keep the labels separate until parsed.
    if ([classes containsObject:@"ytwMacroMarkersPanelItemViewModelHost"] &&
        [role isEqual:@"AXButton"] && !children.count) {
        NSString *label = text(attr(node, @"AXTitle"));
        if (!label.length) label = text(attr(node, @"AXDescription"));
        if (!label.length || label.length > 16512 || _markers.count >= 31000) return false;
        [_markers addObject:label];
        return true;
    }
    if ([classes containsObject:@"ytwTranscriptSegmentViewModelHost"]) {
        if (children.count < 2 || _rows.count >= 30000) return false;
        NSString *time = contents(children.firstObject, 0, _deadline);
        NSMutableArray *parts = [NSMutableArray array];
        for (NSUInteger i = 1; i < children.count; ++i) {
            NSString *part = contents(children[i], 0, _deadline);
            if (part.length) [parts addObject:part];
        }
        if (!time.length || !parts.count) return false;
        [_rows addObject:@[time, [parts componentsJoinedByString:@" "]]];
        return true;
    }
    for (id child in children) {
        @autoreleasepool {
            if (![self visit:child depth:depth+1 inSearch:search]) return false;
        }
    }
    return true;
}
@end

static char *snapshot(id doc, NSString *video, double deadline) {
    NSString *url = address(doc);
    if (!matches(url, video)) return NULL;
    NSString *title = text(attr(doc, @"AXTitle"));
    if (![title hasSuffix:@" - YouTube"]) return NULL;
    CNTranscript *page = [CNTranscript new];
    page.deadline = deadline;
    page.remaining = 50000;
    page.rows = [NSMutableArray array];
    page.markers = [NSMutableArray array];
    page.clocks = [NSMutableArray array];
    page.durations = [NSMutableArray array];
    page.filters = [NSMutableArray array];
    if (![page visit:doc depth:0 inSearch:false]) return NULL;
    // A chapters-only panel has no transcript search field.
    if (!page.rows.count && (!page.markers.count || !page.filters.count)) return NULL;
    for (id field in page.filters) if (!emptyFilter(field)) return NULL;
    if (![url isEqual:address(doc)] || ![title isEqual:text(attr(doc, @"AXTitle"))]) return NULL;
    NSDictionary *result = @{@"url":url, @"title":title, @"clocks":page.clocks,
                             @"durations":page.durations, @"rows":page.rows, @"markers":page.markers};
    NSData *data = [NSJSONSerialization dataWithJSONObject:result options:0 error:nil];
    if (!data.length || data.length > 16 * 1024 * 1024) return NULL;
    char *out = malloc(data.length + 1);
    if (out) {
        memcpy(out, data.bytes, data.length);
        out[data.length] = 0;
    }
    return out;
}

char *cn_panel_read(const char *bundle, const char *idString) {
    @autoreleasepool {
        @try {
            NSString *video = @(idString);
            double deadline = NSProcessInfo.processInfo.systemUptime + 7.5;
            for (NSRunningApplication *app in [NSRunningApplication runningApplicationsWithBundleIdentifier:@(bundle)]) {
                if (app.terminated || ![app.bundleIdentifier isEqual:@(bundle)] || app.processIdentifier <= 0) continue;
                id process = CFBridgingRelease(AXUIElementCreateApplication(app.processIdentifier));
                if (!process) continue;
                for (id window in list(attr(process, @"AXWindows"))) {
                    if (![text(attr(window, @"AXTitle")) containsString:@" - YouTube"]) continue;
                    int budget = 700;
                    id doc = document(window, video, 0, &budget, deadline);
                    if (!doc) continue;
                    char *result = snapshot(doc, video, deadline);
                    if (result) return result;
                }
            }
        } @catch (NSException *exception) {
            // Provider disappeared or returned inconsistent data. Never log page contents.
        }
        return NULL;
    }
}

void cn_panel_free(char *data) { free(data); }
