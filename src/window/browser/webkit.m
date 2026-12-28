// WKWebView owns site data and text entry. The Rust bridge accepts only a
// yield or close signal; no navigation delegate ever sends page information.
#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#import <Carbon/Carbon.h>
#import <CommonCrypto/CommonDigest.h>

typedef void (*HerdrNotify)(const void *, uint8_t);

static BOOL WebURL(NSURL *url) {
    NSString *scheme = url.scheme.lowercaseString;
    return ([scheme isEqualToString:@"https"] || [scheme isEqualToString:@"http"])
        && url.host.length && !url.user && !url.password;
}

static NSURL *Address(NSString *text) {
    NSString *value = [text stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    if (!value.length || value.length > 16384 || [value containsString:@"\\"]
        || [value rangeOfCharacterFromSet:NSCharacterSet.whitespaceAndNewlineCharacterSet].location != NSNotFound)
        return nil;
    if (![value containsString:@"://"]) {
        NSString *host = [NSURL URLWithString:[@"https://" stringByAppendingString:value]].host.lowercaseString;
        BOOL local = host && [@[@"localhost", @"127.0.0.1", @"::1", @"[::1]"] containsObject:host];
        value = [(local ? @"http://" : @"https://") stringByAppendingString:value];
    }
    NSURL *url = [NSURL URLWithString:value];
    if (url.port && (url.port.integerValue < 1 || url.port.integerValue > 65535))
        return nil;
    return WebURL(url) ? url : nil;
}

API_AVAILABLE(macos(14.0))
@interface HerdrBrowserView : NSView <WKNavigationDelegate, WKUIDelegate, NSTextFieldDelegate>
@property(nonatomic) const void *token;
@property(nonatomic) HerdrNotify notifyHost;
@property(nonatomic, strong) WKWebsiteDataStore *store;
@property(nonatomic, strong) WKWebView *web;
@property(nonatomic, strong) NSTextField *address, *welcome, *notice;
@property(nonatomic, strong) NSSearchField *search;
@property(nonatomic, strong) NSButton *back, *forward, *reload, *external, *more, *confirm, *dismiss;
@property(nonatomic, copy) NSString *externalApp;
@property(nonatomic, strong) NSURL *committed, *retry;
@property(nonatomic) BOOL pending, clearing;
@end

@implementation HerdrBrowserView

// Marker checked when GPUI attaches this view. This includes the address bar
// and Find field as well as WKWebView and its nested responders.
- (void)herdrHandlesInputPrivately {}
- (BOOL)isFlipped { return YES; }
- (BOOL)acceptsFirstResponder { return YES; }

- (BOOL)becomeFirstResponder {
    // Defer until GPUI's container has been placed and the responder change
    // has settled. Do not steal focus back from a dialog or another pane.
    dispatch_async(dispatch_get_main_queue(), ^{
        if (self.notifyHost && self.window.firstResponder == self) {
            if (self.committed)
                [self.window makeFirstResponder:self.web];
            else
                [self.address selectText:nil];
        }
    });
    return YES;
}

- (NSButton *)button:(NSString *)title tip:(NSString *)tip action:(SEL)action {
    NSButton *button = [NSButton buttonWithTitle:title target:self action:action];
    button.bordered = NO;
    button.toolTip = tip;
    button.accessibilityLabel = tip;
    button.font = [NSFont systemFontOfSize:15];
    [self addSubview:button];
    return button;
}

- (instancetype)initWithStore:(WKWebsiteDataStore *)store external:(NSString *)external {
    self = [super initWithFrame:NSMakeRect(0, 0, 368, 480)];
    if (!self)
        return nil;
    self.store = store;
    self.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
    self.wantsLayer = YES;
    self.layer.backgroundColor = [NSColor colorWithSRGBRed:0.09 green:0.098 blue:0.114 alpha:1].CGColor;
    self.externalApp = @{
        @"chrome": @"com.google.Chrome", @"chromium": @"org.chromium.Chromium",
        @"firefox": @"org.mozilla.firefox", @"brave": @"com.brave.Browser",
        @"edge": @"com.microsoft.edgemac", @"safari": @"com.apple.Safari"
    }[external];
    self.back = [self button:@"←" tip:@"Back · ⌘[" action:@selector(goBack:)];
    self.forward = [self button:@"→" tip:@"Forward · ⌘]" action:@selector(goForward:)];
    self.reload = [self button:@"↻" tip:@"Reload · ⌘R" action:@selector(refresh:)];
    self.address = [NSTextField textFieldWithString:@""];
    self.address.placeholderString = @"Enter a web address";
    self.address.bezelStyle = NSTextFieldRoundedBezel;
    self.address.usesSingleLineMode = YES;
    self.address.target = self;
    self.address.action = @selector(navigate:);
    self.address.delegate = self;
    [self addSubview:self.address];
    NSString *name = self.externalApp ? external.capitalizedString : @"default browser";
    self.external = [self button:@"↗︎" tip:[@"Open in " stringByAppendingString:name] action:@selector(handoff:)];
    self.more = [self button:@"⋯" tip:@"Clear browsing data" action:@selector(askToClear:)];
    self.notice = [NSTextField wrappingLabelWithString:@""];
    self.notice.font = [NSFont systemFontOfSize:11];
    self.notice.hidden = YES;
    [self addSubview:self.notice];
    self.confirm = [self button:@"Clear" tip:@"Clear site data and sign out" action:@selector(clear:)];
    self.confirm.hidden = YES;
    self.dismiss = [self button:@"×" tip:@"Dismiss" action:@selector(dismiss:)];
    self.dismiss.hidden = YES;
    self.search = [NSSearchField new];
    self.search.placeholderString = @"Find on page";
    self.search.target = self;
    self.search.action = @selector(findNext:);
    self.search.sendsSearchStringImmediately = YES;
    self.search.hidden = YES;
    [self addSubview:self.search];
    self.welcome = [NSTextField wrappingLabelWithString:
        @"Browse with Herdr\n\nSign-ins stay in this Herdr profile until they expire or you clear site data.\n\n⌘L for the address · ⌘F to find"];
    self.welcome.alignment = NSTextAlignmentCenter;
    self.welcome.textColor = NSColor.secondaryLabelColor;
    [self addSubview:self.welcome];
    [self createPage];
    return self;
}

- (void)layout {
    [super layout];
    CGFloat width = self.bounds.size.width, height = self.bounds.size.height;
    BOOL compact = width < 310;
    if (compact) {
        self.address.frame = NSMakeRect(8, 8, MAX(1, width - 16), 24);
        CGFloat step = width / 5;
        NSUInteger index = 0;
        for (NSButton *button in @[self.back, self.forward, self.reload, self.external, self.more])
            button.frame = NSMakeRect(step * index++, 38, step, 28);
    } else {
        self.back.frame = NSMakeRect(4, 6, 26, 28);
        self.forward.frame = NSMakeRect(30, 6, 26, 28);
        self.reload.frame = NSMakeRect(56, 6, 26, 28);
        self.address.frame = NSMakeRect(84, 8, width - 146, 24);
        self.external.frame = NSMakeRect(width - 58, 6, 26, 28);
        self.more.frame = NSMakeRect(width - 32, 6, 26, 28);
    }
    CGFloat top = compact ? 72 : 42;
    self.dismiss.frame = NSMakeRect(width - 32, top, 26, 28);
    if (!self.notice.hidden) {
        CGFloat lines = compact ? 64 : 44;
        self.notice.frame = NSMakeRect(10, top, MAX(1, width - (self.confirm.hidden ? 44 : 104)), lines);
        self.confirm.frame = NSMakeRect(width - 88, top, 54, 28);
        top += lines + 2;
    }
    if (!self.search.hidden) {
        self.search.frame = NSMakeRect(8, top, MAX(1, width - 44), 24);
        top += 30;
    }
    self.welcome.frame = NSMakeRect(24, MAX(top, (height - 110) / 2), MAX(1, width - 48), 144);
    self.web.frame = NSMakeRect(0, top, width, MAX(1, height - top));
}

- (void)createPage {
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    config.websiteDataStore = self.store;
    config.preferences.javaScriptCanOpenWindowsAutomatically = NO;
    self.web = [[WKWebView alloc] initWithFrame:NSZeroRect configuration:config];
    self.web.inspectable = NO;
    self.web.allowsLinkPreview = NO;
    self.web.navigationDelegate = self;
    self.web.UIDelegate = self;
    self.web.hidden = YES;
    [self addSubview:self.web];
    for (NSString *key in @[@"URL", @"loading", @"canGoBack", @"canGoForward"])
        [self.web addObserver:self forKeyPath:key options:0 context:NULL];
    self.committed = self.retry = nil;
    self.pending = NO;
    self.needsLayout = YES;
    [self updateBar];
}

- (void)retirePage {
    if (!self.web)
        return;
    for (NSString *key in @[@"URL", @"loading", @"canGoBack", @"canGoForward"])
        [self.web removeObserver:self forKeyPath:key];
    self.web.navigationDelegate = nil;
    self.web.UIDelegate = nil;
    [self.web stopLoading];
    [self.web removeFromSuperview];
    self.web = nil;
}

- (void)dealloc {
    [self retirePage];
}

- (void)observeValueForKeyPath:(NSString *)key ofObject:(id)object change:(NSDictionary *)change context:(void *)context {
    NSURL *url = self.web.URL;
    if ([key isEqualToString:@"URL"] && !self.pending && self.committed && WebURL(url)
        && [url.scheme isEqual:self.committed.scheme] && [url.host isEqual:self.committed.host]
        && (url.port == self.committed.port || [url.port isEqual:self.committed.port]))
        self.committed = url;
    [self updateBar];
}

- (BOOL)canHandoff {
    return !self.pending && WebURL(self.committed) && [self.committed isEqual:self.web.URL]
        && [self.address.stringValue isEqual:self.committed.absoluteString];
}

- (void)updateBar {
    if (!self.address.currentEditor)
        self.address.stringValue = (self.committed ?: self.retry).absoluteString ?: @"";
    self.address.toolTip = [self.committed.scheme isEqual:@"http"] ? @"Unencrypted HTTP connection" : @"Address · ⌘L";
    self.reload.title = self.web.loading ? @"×" : @"↻";
    self.reload.toolTip = self.web.loading ? @"Stop loading" : @"Reload · ⌘R";
    self.reload.enabled = self.web.loading || self.committed || self.retry;
    self.back.enabled = self.web.canGoBack;
    self.forward.enabled = self.web.canGoForward;
    self.external.enabled = [self canHandoff];
}

- (void)controlTextDidChange:(NSNotification *)event { self.external.enabled = [self canHandoff]; }
- (void)controlTextDidEndEditing:(NSNotification *)event { [self updateBar]; }
- (void)goBack:(id)sender { [self.web goBack]; }
- (void)goForward:(id)sender { [self.web goForward]; }
- (void)refresh:(id)sender {
    if (self.web.loading)
        [self.web stopLoading];
    else if (self.retry)
        [self.web loadRequest:[NSURLRequest requestWithURL:self.retry]];
    else
        [self.web reload];
}

- (void)navigate:(id)sender {
    NSURL *url = Address(self.address.stringValue);
    if (!url) {
        [self message:@"Enter an HTTP or HTTPS address without credentials."];
        return;
    }
    [self dismiss:nil];
    self.web.hidden = NO;
    [self.window makeFirstResponder:self.web];
    [self.web loadRequest:[NSURLRequest requestWithURL:url]];
}

- (void)message:(NSString *)text {
    self.search.hidden = self.confirm.hidden = YES;
    self.notice.hidden = self.dismiss.hidden = NO;
    self.notice.stringValue = text;
    self.needsLayout = YES;
}

- (void)dismiss:(id)sender {
    self.search.hidden = self.confirm.hidden = self.notice.hidden = self.dismiss.hidden = YES;
    self.needsLayout = YES;
}

- (void)askToClear:(id)sender {
    [self message:@"Clear site data and sign out of this Herdr profile?"];
    self.confirm.hidden = NO;
}

- (void)clear:(id)sender {
    if (self.clearing || self.confirm.hidden)
        return;
    self.clearing = YES;
    self.search.stringValue = @"";
    self.address.stringValue = @"";
    self.address.enabled = self.more.enabled = self.external.enabled = NO;
    self.reload.enabled = self.back.enabled = self.forward.enabled = NO;
    [self message:@"Clearing browsing data…"];
    [self retirePage];
    __weak HerdrBrowserView *owner = self;
    [self.store removeDataOfTypes:WKWebsiteDataStore.allWebsiteDataTypes
                    modifiedSince:NSDate.distantPast
                completionHandler:^{
        HerdrBrowserView *view = owner;
        if (!view.notifyHost)
            return;
        view.clearing = NO;
        view.address.enabled = view.more.enabled = YES;
        [view createPage];
        [view message:@"Site data cleared."];
        [view.address selectText:nil];
    }];
}

- (void)handoff:(id)sender {
    if (![self canHandoff])
        return;
    NSWorkspace *workspace = NSWorkspace.sharedWorkspace;
    NSURL *app = self.externalApp
        ? [workspace URLForApplicationWithBundleIdentifier:self.externalApp]
        : [workspace URLForApplicationToOpenURL:self.committed];
    if (!app) {
        [self message:@"Browser unavailable. Check browser_external in settings.json."];
        return;
    }
    __weak HerdrBrowserView *owner = self;
    [workspace openURLs:@[self.committed] withApplicationAtURL:app
          configuration:NSWorkspaceOpenConfiguration.configuration
       completionHandler:^(NSRunningApplication *application, NSError *error) {
        if (error)
            dispatch_async(dispatch_get_main_queue(), ^{
                [owner message:@"Couldn’t open this page in the selected browser."];
            });
    }];
}

- (void)findNext:(id)sender {
    [self.web findString:self.search.stringValue withConfiguration:nil
       completionHandler:^(WKFindResult *result) {}];
}

- (BOOL)performKeyEquivalent:(NSEvent *)event {
    // Match toolbar accelerators only. Leave text, composition, and page
    // events to AppKit's responder chain. Never install a key monitor.
    NSEventModifierFlags mods = event.modifierFlags & (NSEventModifierFlagCommand
        | NSEventModifierFlagControl | NSEventModifierFlagOption | NSEventModifierFlagShift);
    if (mods == NSEventModifierFlagControl && event.keyCode == kVK_Space) {
        if (self.notifyHost)
            self.notifyHost(self.token, 0);
        return YES;
    }
    if (!mods && event.keyCode == kVK_Escape && !self.dismiss.hidden) {
        [self dismiss:nil];
        [self.window makeFirstResponder:self.web];
        return YES;
    }
    if (mods != NSEventModifierFlagCommand || self.clearing)
        return [super performKeyEquivalent:event];
    switch (event.keyCode) {
        case kVK_ANSI_L: [self.address selectText:nil]; return YES;
        case kVK_ANSI_R: [self refresh:nil]; return YES;
        case kVK_ANSI_LeftBracket: [self goBack:nil]; return YES;
        case kVK_ANSI_RightBracket: [self goForward:nil]; return YES;
        case kVK_ANSI_F:
            if (self.committed) {
                [self dismiss:nil];
                self.search.hidden = self.dismiss.hidden = NO;
                [self.search selectText:nil];
            }
            return YES;
        case kVK_ANSI_W:
            if (self.notifyHost)
                self.notifyHost(self.token, 1);
            return YES;
        default: return [super performKeyEquivalent:event];
    }
}

- (void)webView:(WKWebView *)web decidePolicyForNavigationAction:(WKNavigationAction *)action
    decisionHandler:(void (^)(WKNavigationActionPolicy))decide {
    if (!WebURL(action.request.URL)) {
        decide(WKNavigationActionPolicyCancel);
    } else if (!action.targetFrame) {
        decide(WKNavigationActionPolicyCancel);
        if (action.navigationType == WKNavigationTypeLinkActivated)
            [web loadRequest:action.request];
    } else {
        decide(WKNavigationActionPolicyAllow);
    }
}

- (void)webView:(WKWebView *)web decidePolicyForNavigationResponse:(WKNavigationResponse *)response
    decisionHandler:(void (^)(WKNavigationResponsePolicy))decide {
    if (response.canShowMIMEType) {
        decide(WKNavigationResponsePolicyAllow);
    } else {
        decide(WKNavigationResponsePolicyCancel);
        [self message:@"Use your external browser for downloads."];
    }
}

- (void)webView:(WKWebView *)web didStartProvisionalNavigation:(WKNavigation *)navigation {
    self.pending = YES;
    self.retry = nil;
    [self dismiss:nil];
    [self updateBar];
}

- (void)webView:(WKWebView *)web didCommitNavigation:(WKNavigation *)navigation {
    self.pending = NO;
    self.committed = WebURL(web.URL) ? web.URL : nil;
    self.web.hidden = NO;
    [self updateBar];
}

- (void)failed:(NSError *)error {
    self.pending = NO;
    if (error.code != NSURLErrorCancelled) {
        NSURL *url = error.userInfo[NSURLErrorFailingURLErrorKey];
        self.retry = [url isKindOfClass:NSURL.class] && WebURL(url) ? url : nil;
        self.committed = nil;
        self.web.hidden = YES;
        [self message:@"Couldn’t load this page. Check the address or reload to retry."];
    }
    [self updateBar];
}

- (void)webView:(WKWebView *)web didFailNavigation:(WKNavigation *)navigation withError:(NSError *)error {
    [self failed:error];
}
- (void)webView:(WKWebView *)web didFailProvisionalNavigation:(WKNavigation *)navigation withError:(NSError *)error {
    [self failed:error];
}
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)web {
    [self message:@"The page stopped. Reload to try again."];
}
- (void)webView:(WKWebView *)web didReceiveAuthenticationChallenge:(NSURLAuthenticationChallenge *)challenge
    completionHandler:(void (^)(NSURLSessionAuthChallengeDisposition, NSURLCredential *))completion {
    BOOL tls = [challenge.protectionSpace.authenticationMethod isEqual:NSURLAuthenticationMethodServerTrust];
    completion(tls ? NSURLSessionAuthChallengePerformDefaultHandling : NSURLSessionAuthChallengeCancelAuthenticationChallenge, nil);
}
- (void)webView:(WKWebView *)web runOpenPanelWithParameters:(WKOpenPanelParameters *)parameters
    initiatedByFrame:(WKFrameInfo *)frame completionHandler:(void (^)(NSArray<NSURL *> *))completion {
    completion(nil);
    [self message:@"Use an external browser to choose local files."];
}
- (void)webView:(WKWebView *)web requestMediaCapturePermissionForOrigin:(WKSecurityOrigin *)origin
    initiatedByFrame:(WKFrameInfo *)frame type:(WKMediaCaptureType)type
    decisionHandler:(void (^)(WKPermissionDecision))decide {
    decide(WKPermissionDecisionDeny);
}
@end

void *herdr_browser_create(const char *home, const char *external, const void *token, HerdrNotify notify) {
    if (@available(macOS 14.0, *)) {
        // A named store is isolated from Safari and WebKit's default store.
        // Derive the same identifier on every launch for this app home only.
        unsigned char digest[CC_SHA256_DIGEST_LENGTH];
        CC_SHA256(home, (CC_LONG)strlen(home), digest);
        NSUUID *identifier = [[NSUUID alloc] initWithUUIDBytes:digest];
        WKWebsiteDataStore *store = [WKWebsiteDataStore dataStoreForIdentifier:identifier];
        if (!store)
            return NULL;
        HerdrBrowserView *view = [[HerdrBrowserView alloc] initWithStore:store
            external:[NSString stringWithUTF8String:external]];
        view.token = token;
        view.notifyHost = notify;
        return (__bridge_retained void *)view;
    }
    return NULL;
}

void herdr_browser_edit(void *raw) {
    if (@available(macOS 14.0, *)) {
        HerdrBrowserView *view = (__bridge HerdrBrowserView *)raw;
        if (view.notifyHost && view.window.isKeyWindow && !view.clearing)
            [view.address selectText:nil];
    }
}

void herdr_browser_release(void *raw) {
    if (@available(macOS 14.0, *)) {
        HerdrBrowserView *view = (__bridge_transfer HerdrBrowserView *)raw;
        view.notifyHost = NULL;
        view.token = NULL;
        [view retirePage];
    }
}
