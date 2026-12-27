// The WebKit pages of the project browser. Compiled with ARC, unlike its neighbors.
//
// A page lives below the host view of its window, which leaves a transparent hole over it. The host
// view therefore receives every mouse event and forwards the ones that belong to the page.
#import "browser.h"

#import <WebKit/WebKit.h>

@class WarpBrowserPage;

typedef NS_ENUM(uint32_t, WarpBrowserEvent) {
    WarpBrowserEventSource = 0,
    WarpBrowserEventTitle = 1,
    WarpBrowserEventHistory = 2,
    WarpBrowserEventStarted = 3,
    WarpBrowserEventCompleted = 4,
    WarpBrowserEventCloseRequested = 5,
    WarpBrowserEventProcessEnded = 6,
    WarpBrowserEventNewWindow = 7,
};

typedef NS_ENUM(uint32_t, WarpBrowserCommand) {
    WarpBrowserCommandReload = 0,
    WarpBrowserCommandBack = 1,
    WarpBrowserCommandForward = 2,
    WarpBrowserCommandStop = 3,
    WarpBrowserCommandInspect = 4,
};

void warp_browser_page_event(WarpBrowserPage *page, void *context, WarpBrowserEvent event,
                             uint64_t navigation, BOOL success, int32_t error, NSString *address);
void warp_browser_evaluated(void *completion, NSString *result, NSString *error);
BOOL warp_browser_is_app_shortcut(NSEvent *event);

// WebKit's private interface, always checked with respondsToSelector: before use.
@interface WKWebView (WarpPrivate)
- (BOOL)_isPlayingAudio;
- (void)_setPageMuted:(NSUInteger)state;
- (void)_setIgnoresMouseMoveEvents:(BOOL)ignores;
- (void)_loadAlternateHTMLString:(NSString *)html
                         baseURL:(NSURL *)baseURL
               forUnreachableURL:(NSURL *)unreachableURL;
- (id)_inspector;
@end

@interface NSObject (WarpWebInspector)
- (void)show;
- (void)detach;
@end

/// Makes sites that sort browsers by name treat the page as the Safari it is.
static NSString *const kApplicationName = @"Version/18.6 Safari/605.1.15";

static BOOL is_web_url(NSURL *url) {
    NSString *scheme = url.scheme.lowercaseString;
    return [scheme isEqualToString:@"http"] || [scheme isEqualToString:@"https"];
}

static NSString *escape_html(NSString *text) {
    text = [text stringByReplacingOccurrencesOfString:@"&" withString:@"&amp;"];
    text = [text stringByReplacingOccurrencesOfString:@"<" withString:@"&lt;"];
    return [text stringByReplacingOccurrencesOfString:@">" withString:@"&gt;"];
}

@interface WarpWebView : WKWebView <WarpKeyboardOwner>
@end

@implementation WarpWebView

- (BOOL)leavesKeyToApp:(NSEvent *)event {
    return warp_browser_is_app_shortcut(event);
}

/// The menu bar edits what the app has selected, so the page runs its own editing commands. WebKit
/// offers a key to the document first and sends it here again, declining it, when it goes unused.
- (BOOL)performKeyEquivalent:(NSEvent *)event {
    if ([super performKeyEquivalent:event]) return YES;
    if (self.window.firstResponder != self) return NO;
    NSEventModifierFlags modifiers =
        event.modifierFlags & (NSEventModifierFlagCommand | NSEventModifierFlagShift |
                               NSEventModifierFlagOption | NSEventModifierFlagControl);
    NSString *key = event.charactersIgnoringModifiers.lowercaseString;
    SEL action = NULL;
    if (modifiers == NSEventModifierFlagCommand) {
        if ([key isEqualToString:@"a"]) action = @selector(selectAll:);
        if ([key isEqualToString:@"c"]) action = @selector(copy:);
        if ([key isEqualToString:@"v"]) action = @selector(paste:);
        if ([key isEqualToString:@"x"]) action = @selector(cut:);
        if ([key isEqualToString:@"z"]) action = NSSelectorFromString(@"undo:");
    } else if (modifiers == (NSEventModifierFlagCommand | NSEventModifierFlagShift)) {
        if ([key isEqualToString:@"v"]) action = @selector(pasteAsPlainText:);
        if ([key isEqualToString:@"z"]) action = NSSelectorFromString(@"redo:");
    }
    return action && [NSApp sendAction:action to:nil from:self];
}

@end

@interface WarpBrowserContainer : NSView
@end

@implementation WarpBrowserContainer

/// A key no one used ends here instead of making the system beep.
- (void)keyDown:(NSEvent *)event {
}

@end

/// Answers what pages ask of the window around them: dialogs, files, downloads and pop-ups.
@interface WarpBrowserUI : NSObject <WKUIDelegate>
@end

/// A window a page opened with its own size, such as a sign-in that reports back to the page.
@interface WarpBrowserPopup : WarpBrowserUI <NSWindowDelegate>
- (WKWebView *)openWithConfiguration:(WKWebViewConfiguration *)configuration
                            features:(WKWindowFeatures *)features;
@end

@implementation WarpBrowserUI

- (void)ask:(NSString *)message
          frame:(WKFrameInfo *)frame
        webView:(WKWebView *)webView
      cancelable:(BOOL)cancelable
           field:(NSTextField *)field
      completion:(void (^)(BOOL accepted))completion {
    NSWindow *window = webView.window;
    if (!window || webView.isHiddenOrHasHiddenAncestor) {
        completion(NO);
        return;
    }
    NSAlert *alert = [[NSAlert alloc] init];
    NSString *host = frame.securityOrigin.host;
    alert.messageText = host.length > 0 ? host : @"Página";
    alert.informativeText = message ?: @"";
    [alert addButtonWithTitle:@"OK"];
    if (cancelable) [alert addButtonWithTitle:@"Cancelar"];
    if (field) {
        alert.accessoryView = field;
        alert.window.initialFirstResponder = field;
    }
    [alert beginSheetModalForWindow:window
                  completionHandler:^(NSModalResponse response) {
                    completion(response == NSAlertFirstButtonReturn);
                  }];
}

- (void)webView:(WKWebView *)webView
    runJavaScriptAlertPanelWithMessage:(NSString *)message
                      initiatedByFrame:(WKFrameInfo *)frame
                     completionHandler:(void (^)(void))completionHandler {
    [self ask:message
             frame:frame
           webView:webView
        cancelable:NO
             field:nil
        completion:^(BOOL accepted) {
          completionHandler();
        }];
}

- (void)webView:(WKWebView *)webView
    runJavaScriptConfirmPanelWithMessage:(NSString *)message
                        initiatedByFrame:(WKFrameInfo *)frame
                       completionHandler:(void (^)(BOOL))completionHandler {
    [self ask:message
             frame:frame
           webView:webView
        cancelable:YES
             field:nil
        completion:completionHandler];
}

- (void)webView:(WKWebView *)webView
    runJavaScriptTextInputPanelWithPrompt:(NSString *)prompt
                              defaultText:(NSString *)defaultText
                         initiatedByFrame:(WKFrameInfo *)frame
                        completionHandler:(void (^)(NSString *))completionHandler {
    NSTextField *field = [[NSTextField alloc] initWithFrame:NSMakeRect(0, 0, 280, 24)];
    field.stringValue = defaultText ?: @"";
    [self ask:prompt
             frame:frame
           webView:webView
        cancelable:YES
             field:field
        completion:^(BOOL accepted) {
          completionHandler(accepted ? field.stringValue : nil);
        }];
}

- (void)webView:(WKWebView *)webView
    runOpenPanelWithParameters:(WKOpenPanelParameters *)parameters
              initiatedByFrame:(WKFrameInfo *)frame
             completionHandler:(void (^)(NSArray<NSURL *> *))completionHandler {
    NSWindow *window = webView.window;
    if (!window) {
        completionHandler(nil);
        return;
    }
    NSOpenPanel *panel = [NSOpenPanel openPanel];
    panel.allowsMultipleSelection = parameters.allowsMultipleSelection;
    if (@available(macOS 10.13.4, *)) panel.canChooseDirectories = parameters.allowsDirectories;
    [panel beginSheetModalForWindow:window
                  completionHandler:^(NSModalResponse response) {
                    completionHandler(response == NSModalResponseOK ? panel.URLs : nil);
                  }];
}

- (WKWebView *)webView:(WKWebView *)webView
    createWebViewWithConfiguration:(WKWebViewConfiguration *)configuration
               forNavigationAction:(WKNavigationAction *)action
                    windowFeatures:(WKWindowFeatures *)features {
    return [[[WarpBrowserPopup alloc] init] openWithConfiguration:configuration features:features];
}

@end

@implementation WarpBrowserPopup {
    NSWindow *_window;
    WKWebView *_webView;
}

/// Pop-ups own themselves until their window closes.
static NSMutableSet<WarpBrowserPopup *> *open_popups;

- (WKWebView *)openWithConfiguration:(WKWebViewConfiguration *)configuration
                            features:(WKWindowFeatures *)features {
    CGFloat width = MAX(features.width ? features.width.doubleValue : 520, 320);
    CGFloat height = MAX(features.height ? features.height.doubleValue : 640, 240);
    NSRect frame = NSMakeRect(0, 0, width, height);
    _webView = [[WKWebView alloc] initWithFrame:frame configuration:configuration];
    _webView.UIDelegate = self;
    _window = [[NSWindow alloc]
        initWithContentRect:frame
                  styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
                            NSWindowStyleMaskResizable
                    backing:NSBackingStoreBuffered
                      defer:NO];
    _window.releasedWhenClosed = NO;
    _window.contentView = _webView;
    _window.delegate = self;
    [_webView addObserver:self forKeyPath:@"URL" options:0 context:NULL];
    if (!open_popups) open_popups = [NSMutableSet set];
    [open_popups addObject:self];
    [_window center];
    // The page asks for the pop-up in the middle of an event the app may still be handling.
    NSWindow *window = _window;
    dispatch_async(dispatch_get_main_queue(), ^{
      [window makeKeyAndOrderFront:nil];
    });
    return _webView;
}

- (void)observeValueForKeyPath:(NSString *)keyPath
                      ofObject:(id)object
                        change:(NSDictionary *)change
                       context:(void *)context {
    // The user may be about to type a password here, so the title is the site, not the page's text.
    _window.title = _webView.URL.host ?: @"";
}

- (void)webViewDidClose:(WKWebView *)webView {
    [_window close];
}

- (void)windowWillClose:(NSNotification *)notification {
    [_webView removeObserver:self forKeyPath:@"URL"];
    _webView.UIDelegate = nil;
    _window.delegate = nil;
    [open_popups removeObject:self];
}

@end

@interface WarpBrowserPage : WarpBrowserUI <WKNavigationDelegate, WKDownloadDelegate>
@property(nonatomic) void *context;
@property(nonatomic, readonly) WarpWebView *webView;
@property(nonatomic, readonly) NSView *container;
@end

@implementation WarpBrowserPage {
    __weak NSView *_hostView;
    NSColor *_loadingColor;
    uint64_t _navigation;
    /// An address asked for by the host is in the URL property before its document exists.
    BOOL _awaitingCommit;
    /// The page that explains a failure, which is not a navigation of the user.
    BOOL _showingFailure;
    NSEvent *_lastForwarded;
}

- (instancetype)initWithHostView:(NSView *)hostView context:(void *)context {
    self = [super init];
    _context = context;
    _hostView = hostView;
    WKWebViewConfiguration *configuration = [[WKWebViewConfiguration alloc] init];
    configuration.applicationNameForUserAgent = kApplicationName;
    configuration.preferences.javaScriptCanOpenWindowsAutomatically = NO;
    [configuration.preferences setValue:@YES forKey:@"developerExtrasEnabled"];
    if (@available(macOS 12.3, *)) configuration.preferences.elementFullscreenEnabled = YES;

    _container = [[WarpBrowserContainer alloc] initWithFrame:NSZeroRect];
    _container.wantsLayer = YES;
    _container.layer.masksToBounds = YES;
    _container.autoresizesSubviews = NO;
    _container.autoresizingMask = NSViewMinYMargin;
    _container.hidden = YES;

    _webView = [[WarpWebView alloc] initWithFrame:NSZeroRect configuration:configuration];
    _webView.navigationDelegate = self;
    _webView.UIDelegate = self;
    _webView.allowsBackForwardNavigationGestures = YES;
    // The container paints the color behind the page, so nothing flashes white while it loads.
    [_webView setValue:@NO forKey:@"drawsBackground"];
    if (@available(macOS 13.3, *)) _webView.inspectable = YES;
    [_container addSubview:_webView];
    [hostView.superview addSubview:_container positioned:NSWindowBelow relativeTo:hostView];

    for (NSString *key in [WarpBrowserPage observedKeys]) {
        [_webView addObserver:self forKeyPath:key options:0 context:NULL];
    }
    return self;
}

+ (NSArray<NSString *> *)observedKeys {
    return @[ @"URL", @"title", @"canGoBack", @"canGoForward", @"loading" ];
}

- (void)close {
    if (!_webView) return;
    _context = NULL;
    for (NSString *key in [WarpBrowserPage observedKeys]) {
        [_webView removeObserver:self forKeyPath:key];
    }
    _webView.navigationDelegate = nil;
    _webView.UIDelegate = nil;
    [_webView stopLoading];
    [_container removeFromSuperview];
    [_webView removeFromSuperview];
    _webView = nil;
}

- (void)emit:(WarpBrowserEvent)event {
    [self emit:event success:NO error:0 address:nil];
}

- (void)emit:(WarpBrowserEvent)event
     success:(BOOL)success
       error:(int32_t)error
     address:(NSString *)address {
    if (_context) {
        warp_browser_page_event(self, _context, event, _navigation, success, error, address);
    }
}

- (void)observeValueForKeyPath:(NSString *)keyPath
                      ofObject:(id)object
                        change:(NSDictionary *)change
                       context:(void *)context {
    if ([keyPath isEqualToString:@"URL"]) {
        if (!_awaitingCommit) [self emit:WarpBrowserEventSource];
        [self paintBackground];
    } else if ([keyPath isEqualToString:@"title"]) {
        [self emit:WarpBrowserEventTitle];
    } else if ([keyPath isEqualToString:@"loading"]) {
        // Going to another part of the same document ends without a commit.
        if (!_webView.loading && _awaitingCommit) {
            _awaitingCommit = NO;
            [self emit:WarpBrowserEventSource];
        }
    } else {
        [self emit:WarpBrowserEventHistory];
    }
}

- (void)load:(NSString *)address {
    NSURL *url = [NSURL URLWithString:address];
    if (!url) return;
    _awaitingCommit = YES;
    [_webView loadRequest:[NSURLRequest requestWithURL:url]];
}

- (void)run:(WarpBrowserCommand)command {
    switch (command) {
        case WarpBrowserCommandReload:
            [_webView reload];
            break;
        case WarpBrowserCommandBack:
            [_webView goBack];
            break;
        case WarpBrowserCommandForward:
            [_webView goForward];
            break;
        case WarpBrowserCommandStop:
            [_webView stopLoading];
            break;
        case WarpBrowserCommandInspect: {
            if (![_webView respondsToSelector:@selector(_inspector)]) break;
            id inspector = [_webView _inspector];
            if ([inspector respondsToSelector:@selector(show)]) [inspector show];
            // Docked, it would share the area the host keeps resizing for the page.
            if ([inspector respondsToSelector:@selector(detach)]) [inspector detach];
            break;
        }
    }
}

#pragma mark - Appearance

/// `bounds` and `visible` count from the top left corner of the host view.
- (void)setBounds:(NSRect)bounds visible:(NSRect)visible {
    NSView *hostView = _hostView;
    NSView *superview = _container.superview;
    if (!hostView || !superview) return;
    NSRect area = visible;
    area.origin.y = NSHeight(hostView.bounds) - NSMaxY(visible);
    area = [superview convertRect:area fromView:hostView];
    NSRect page = NSMakeRect(NSMinX(bounds) - NSMinX(visible), NSMaxY(visible) - NSMaxY(bounds),
                             NSWidth(bounds), NSHeight(bounds));
    if (!NSEqualRects(_container.frame, area)) _container.frame = area;
    if (!NSEqualRects(_webView.frame, page)) _webView.frame = page;
}

- (void)setLoadingColor:(NSColor *)color {
    _loadingColor = color;
    [self paintBackground];
}

/// Pages written for a white canvas set no background; blank ones follow the theme of the host.
- (void)paintBackground {
    BOOL hasDocument =
        !_awaitingCommit && _webView.URL && ![_webView.URL.scheme isEqualToString:@"about"];
    NSColor *color = hasDocument || !_loadingColor ? NSColor.whiteColor : _loadingColor;
    _container.layer.backgroundColor = color.CGColor;
}

#pragma mark - Input

/// Sends the event the app is handling to the page, once that handling ends. Returns whether it
/// presses the left button, whose drags and release the page then expects.
- (BOOL)forwardCurrentEvent:(BOOL)takesKeyboard {
    NSEvent *event = NSApp.currentEvent;
    // The app repeats drags on its own while the pointer is still.
    if (!event || event == _lastForwarded || event.window != _container.window) return NO;
    SEL action = NULL;
    switch (event.type) {
        case NSEventTypeLeftMouseDown:
            action = @selector(mouseDown:);
            break;
        case NSEventTypeLeftMouseUp:
            action = @selector(mouseUp:);
            break;
        case NSEventTypeLeftMouseDragged:
            action = @selector(mouseDragged:);
            break;
        case NSEventTypeRightMouseDown:
            action = @selector(rightMouseDown:);
            break;
        case NSEventTypeScrollWheel:
            action = @selector(scrollWheel:);
            break;
        default:
            return NO;
    }
    _lastForwarded = event;
    WarpWebView *webView = _webView;
    dispatch_async(dispatch_get_main_queue(), ^{
      if (takesKeyboard) [webView.window makeFirstResponder:webView];
      [NSApp sendAction:action to:webView from:event];
    });
    return event.type == NSEventTypeLeftMouseDown;
}

- (void)setPointerOver:(BOOL)over {
    if ([_webView respondsToSelector:@selector(_setIgnoresMouseMoveEvents:)]) {
        [_webView _setIgnoresMouseMoveEvents:!over];
    }
    if (!over) [NSCursor.arrowCursor set];
}

- (void)focusPage:(BOOL)page {
    NSView *target = page ? _webView : _hostView;
    WarpWebView *webView = _webView;
    // Losing focus ends text composition, which calls back into the app.
    dispatch_async(dispatch_get_main_queue(), ^{
      NSWindow *window = target.window;
      // The host takes the keyboard back only from the page, never from another control.
      if (page || window.firstResponder == webView) [window makeFirstResponder:target];
    });
}

#pragma mark - Scripts

- (void)evaluate:(NSString *)body isolated:(BOOL)isolated completion:(void *)completion {
    if (@available(macOS 11.0, *)) {
        WKContentWorld *world =
            isolated ? [WKContentWorld worldWithName:@"kikito"] : WKContentWorld.pageWorld;
        [_webView callAsyncJavaScript:body
                            arguments:nil
                              inFrame:nil
                       inContentWorld:world
                    completionHandler:^(id result, NSError *error) {
                      if (error) {
                          NSString *message =
                              error.userInfo[@"WKJavaScriptExceptionMessage"]
                                  ?: error.localizedDescription;
                          warp_browser_evaluated(completion, nil, message ?: @"unknown error");
                      } else {
                          BOOL text = [result isKindOfClass:NSString.class];
                          warp_browser_evaluated(completion, text ? result : @"null", nil);
                      }
                    }];
    } else {
        warp_browser_evaluated(completion, nil, @"requires macOS 11");
    }
}

#pragma mark - Navigation

- (void)webView:(WKWebView *)webView
    didStartProvisionalNavigation:(WKNavigation *)navigation {
    if (_showingFailure) return;
    _navigation += 1;
    [self emit:WarpBrowserEventStarted];
}

- (void)webView:(WKWebView *)webView didCommitNavigation:(WKNavigation *)navigation {
    _awaitingCommit = NO;
    [self paintBackground];
    if (!_showingFailure) [self emit:WarpBrowserEventSource];
}

- (void)webView:(WKWebView *)webView didFinishNavigation:(WKNavigation *)navigation {
    if (_showingFailure) {
        _showingFailure = NO;
        return;
    }
    [self emit:WarpBrowserEventCompleted success:YES error:0 address:nil];
}

- (void)webView:(WKWebView *)webView
    didFailNavigation:(WKNavigation *)navigation
            withError:(NSError *)error {
    if (_showingFailure) {
        _showingFailure = NO;
        return;
    }
    [self emit:WarpBrowserEventCompleted success:NO error:(int32_t)error.code address:nil];
}

- (void)webView:(WKWebView *)webView
    didFailProvisionalNavigation:(WKNavigation *)navigation
                       withError:(NSError *)error {
    if (_showingFailure) {
        _showingFailure = NO;
        return;
    }
    _awaitingCommit = NO;
    [self emit:WarpBrowserEventCompleted success:NO error:(int32_t)error.code address:nil];
    // Cancelled loads and downloads leave the previous document in place.
    if ([error.domain isEqualToString:NSURLErrorDomain] && error.code != NSURLErrorCancelled) {
        [self showFailure:error];
    }
}

- (void)showFailure:(NSError *)error {
    NSURL *url = error.userInfo[NSURLErrorFailingURLErrorKey];
    if (!url || ![_webView respondsToSelector:@selector
                           (_loadAlternateHTMLString:baseURL:forUnreachableURL:)]) {
        return;
    }
    NSString *html = [NSString
        stringWithFormat:@"<!doctype html><meta charset=utf-8><title>%@</title><style>"
                         @":root{color-scheme:light dark}body{font:15px -apple-system;margin:20vh "
                         @"auto;max-width:520px;padding:0 24px;background:Canvas;color:CanvasText}"
                         @"p{opacity:.7;overflow-wrap:anywhere}</style><h2>Não foi possível abrir "
                         @"a página</h2><p>%@</p><p>%@</p>",
                         escape_html(url.host ?: @""), escape_html(error.localizedDescription),
                         escape_html(url.absoluteString)];
    _showingFailure = YES;
    [_webView _loadAlternateHTMLString:html baseURL:url forUnreachableURL:url];
}

- (void)webViewWebContentProcessDidTerminate:(WKWebView *)webView {
    _showingFailure = NO;
    _awaitingCommit = NO;
    [self emit:WarpBrowserEventProcessEnded];
}

- (void)webView:(WKWebView *)webView
    decidePolicyForNavigationAction:(WKNavigationAction *)action
                    decisionHandler:(void (^)(WKNavigationActionPolicy))decisionHandler {
    NSURL *url = action.request.URL;
    BOOL clicked = action.navigationType == WKNavigationTypeLinkActivated;
    if (@available(macOS 11.3, *)) {
        if (action.shouldPerformDownload) {
            decisionHandler(WKNavigationActionPolicyDownload);
            return;
        }
    }
    if (clicked && (action.modifierFlags & NSEventModifierFlagCommand) && is_web_url(url)) {
        decisionHandler(WKNavigationActionPolicyCancel);
        [self emit:WarpBrowserEventNewWindow success:NO error:0 address:url.absoluteString];
        return;
    }
    NSString *scheme = url.scheme.lowercaseString;
    if ([@[ @"mailto", @"tel" ] containsObject:scheme ?: @""]) {
        decisionHandler(WKNavigationActionPolicyCancel);
        if (clicked) [NSWorkspace.sharedWorkspace openURL:url];
        return;
    }
    decisionHandler(WKNavigationActionPolicyAllow);
}

- (void)webView:(WKWebView *)webView
    decidePolicyForNavigationResponse:(WKNavigationResponse *)response
                      decisionHandler:(void (^)(WKNavigationResponsePolicy))decisionHandler {
    if (@available(macOS 11.3, *)) {
        NSString *disposition = nil;
        if ([response.response isKindOfClass:NSHTTPURLResponse.class] && response.forMainFrame) {
            disposition = [(NSHTTPURLResponse *)response.response
                valueForHTTPHeaderField:@"Content-Disposition"];
        }
        if (!response.canShowMIMEType || [disposition.lowercaseString hasPrefix:@"attachment"]) {
            decisionHandler(WKNavigationResponsePolicyDownload);
            return;
        }
    }
    decisionHandler(WKNavigationResponsePolicyAllow);
}

#pragma mark - Windows

- (WKWebView *)webView:(WKWebView *)webView
    createWebViewWithConfiguration:(WKWebViewConfiguration *)configuration
               forNavigationAction:(WKNavigationAction *)action
                    windowFeatures:(WKWindowFeatures *)features {
    // Windows with their own size talk back to the page that opened them; the rest become tabs.
    if (!features.width && !features.height && is_web_url(action.request.URL)) {
        [self emit:WarpBrowserEventNewWindow
             success:NO
               error:0
             address:action.request.URL.absoluteString];
        return nil;
    }
    return [super webView:webView
        createWebViewWithConfiguration:configuration
                   forNavigationAction:action
                        windowFeatures:features];
}

- (void)webViewDidClose:(WKWebView *)webView {
    [self emit:WarpBrowserEventCloseRequested];
}

#pragma mark - Downloads

- (void)webView:(WKWebView *)webView
     navigationAction:(WKNavigationAction *)action
    didBecomeDownload:(WKDownload *)download API_AVAILABLE(macos(11.3)) {
    download.delegate = self;
}

- (void)webView:(WKWebView *)webView
    navigationResponse:(WKNavigationResponse *)response
     didBecomeDownload:(WKDownload *)download API_AVAILABLE(macos(11.3)) {
    download.delegate = self;
}

- (void)download:(WKDownload *)download
    decideDestinationUsingResponse:(NSURLResponse *)response
                 suggestedFilename:(NSString *)suggestedFilename
                 completionHandler:(void (^)(NSURL *))completionHandler
    API_AVAILABLE(macos(11.3)) {
    NSFileManager *files = NSFileManager.defaultManager;
    NSURL *folder = [files URLsForDirectory:NSDownloadsDirectory
                                  inDomains:NSUserDomainMask].firstObject;
    // The name comes from the site and must not leave the folder.
    NSString *name = suggestedFilename.lastPathComponent;
    if (name.length == 0 || [name hasPrefix:@"."] || [name isEqualToString:@"/"]) {
        name = @"download";
    }
    NSURL *destination = [folder URLByAppendingPathComponent:name];
    for (NSUInteger copy = 1; [files fileExistsAtPath:destination.path]; copy++) {
        NSString *numbered = [NSString
            stringWithFormat:@"%@ (%lu)", name.stringByDeletingPathExtension, (unsigned long)copy];
        if (name.pathExtension.length > 0) {
            numbered = [numbered stringByAppendingPathExtension:name.pathExtension];
        }
        destination = [folder URLByAppendingPathComponent:numbered];
    }
    completionHandler(destination);
}

- (void)download:(WKDownload *)download
    didFailWithError:(NSError *)error
          resumeData:(NSData *)resumeData API_AVAILABLE(macos(11.3)) {
    NSLog(@"Browser download failed: %@", error.localizedDescription);
}

@end

#pragma mark - Interface for Rust

NS_RETURNS_RETAINED WarpBrowserPage *warp_browser_page_create(NSView *hostView, void *context) {
    return [[WarpBrowserPage alloc] initWithHostView:hostView context:context];
}

void warp_browser_page_close(WarpBrowserPage *page) { [page close]; }

void warp_browser_page_load(WarpBrowserPage *page, NSString *address) { [page load:address]; }

void warp_browser_page_run(WarpBrowserPage *page, WarpBrowserCommand command) {
    [page run:command];
}

void warp_browser_page_set_bounds(WarpBrowserPage *page, NSRect bounds, NSRect visible) {
    [page setBounds:bounds visible:visible];
}

CGFloat warp_browser_page_backing_scale(WarpBrowserPage *page) {
    NSWindow *window = page.container.window;
    return window ? window.backingScaleFactor : 1;
}

void warp_browser_page_set_hidden(WarpBrowserPage *page, BOOL hidden) {
    page.container.hidden = hidden;
}

void warp_browser_page_set_loading_color(WarpBrowserPage *page, CGFloat red, CGFloat green,
                                         CGFloat blue) {
    [page setLoadingColor:[NSColor colorWithSRGBRed:red green:green blue:blue alpha:1]];
}

void warp_browser_page_set_zoom(WarpBrowserPage *page, CGFloat zoom) {
    if (@available(macOS 11.0, *)) page.webView.pageZoom = zoom;
}

BOOL warp_browser_page_set_muted(WarpBrowserPage *page, BOOL muted) {
    if (![page.webView respondsToSelector:@selector(_setPageMuted:)]) return NO;
    [page.webView _setPageMuted:muted ? 1 : 0];
    return YES;
}

BOOL warp_browser_page_is_playing_audio(WarpBrowserPage *page) {
    return [page.webView respondsToSelector:@selector(_isPlayingAudio)] &&
           [page.webView _isPlayingAudio];
}

BOOL warp_browser_page_forward_event(WarpBrowserPage *page, BOOL takesKeyboard) {
    return [page forwardCurrentEvent:takesKeyboard];
}

void warp_browser_page_set_pointer_over(WarpBrowserPage *page, BOOL over) {
    [page setPointerOver:over];
}

void warp_browser_page_focus(WarpBrowserPage *page, BOOL takesKeyboard) {
    [page focusPage:takesKeyboard];
}

void warp_browser_page_evaluate(WarpBrowserPage *page, NSString *body, BOOL isolated,
                                void *completion) {
    if (page.webView) {
        [page evaluate:body isolated:isolated completion:completion];
    } else {
        warp_browser_evaluated(completion, nil, @"the page is closed");
    }
}

NSString *warp_browser_page_url(WarpBrowserPage *page) {
    return page.webView.URL.absoluteString ?: @"about:blank";
}

NSString *warp_browser_page_title(WarpBrowserPage *page) { return page.webView.title ?: @""; }

BOOL warp_browser_page_can_go_back(WarpBrowserPage *page) { return page.webView.canGoBack; }

BOOL warp_browser_page_can_go_forward(WarpBrowserPage *page) { return page.webView.canGoForward; }
