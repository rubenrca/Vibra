#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#include "visualize_bridge.h"

// WKWebView is a native child of GPUI's Metal view. The clipping view
// follows the visible part of a card, not the scrollable document's origin.
@interface VibraVisualWebView : WKWebView
@property(nonatomic, weak) NSView *scrollParent;
@end

@implementation VibraVisualWebView
- (void)scrollWheel:(NSEvent *)event {
    if (self.scrollParent && !(event.modifierFlags & NSEventModifierFlagOption))
        [self.scrollParent scrollWheel:event];
    else
        [super scrollWheel:event];
}
- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)sender {
    return NSDragOperationNone;
}
- (BOOL)performDragOperation:(id<NSDraggingInfo>)sender {
    return NO;
}
- (void)willOpenMenu:(NSMenu *)menu withEvent:(NSEvent *)event {
    [menu removeAllItems];
}
@end

@interface VibraVisualPanel : NSPanel
@end
@implementation VibraVisualPanel
- (void)cancelOperation:(id)sender {
    [self close];
}
@end

@interface VibraVisual : NSView <WKNavigationDelegate, WKUIDelegate, WKScriptMessageHandler, NSWindowDelegate>
@property(nonatomic, strong) VibraVisualWebView *web;
@property(nonatomic, strong) VibraVisualPanel *panel;
@property(nonatomic) VibraVisualUpdate report;
@property(nonatomic) void *context;
@property(nonatomic) BOOL inlineChat;
@property(nonatomic) CGFloat contentHeight;
@property(nonatomic) NSRect documentFrame;
@property(nonatomic, strong) id eventMonitor;
@end

@implementation VibraVisual
- (BOOL)isFlipped { return YES; }

- (void)updateDocument {
    if (self.panel) return;
    self.web.frame = self.documentFrame;
    self.web.scrollParent = self.inlineChat && self.contentHeight <= NSHeight(self.documentFrame) + 1
        ? self.superview : nil;
}

- (BOOL)returnFocus {
    NSResponder *responder = self.window.firstResponder;
    if ([responder isKindOfClass:NSView.class] && [(NSView *)responder isDescendantOf:self])
        return [self.window makeFirstResponder:self.superview];
    return NO;
}

- (void)hide {
    if (self.panel) [self.panel close];
    [self returnFocus];
    self.hidden = YES;
}

- (void)tearDown {
    // Remove the strong reference held by WKUserContentController and
    // disconnect Rust before any asynchronous WebKit completion can run.
    self.report = NULL;
    self.context = NULL;
    if (self.eventMonitor) [NSEvent removeMonitor:self.eventMonitor];
    self.eventMonitor = nil;
    [self.web.configuration.userContentController removeScriptMessageHandlerForName:@"vibraVisual"];
    self.web.UIDelegate = nil;
    self.web.navigationDelegate = nil;
    [self.web stopLoading];
    [self hide];
    [self.web removeFromSuperview];
    [self removeFromSuperview];
}

- (void)windowWillClose:(NSNotification *)notification {
    if (notification.object != self.panel) return;
    [self.panel.parentWindow removeChildWindow:self.panel];
    self.panel.delegate = nil;
    [self.web removeFromSuperview];
    self.panel = nil;
    self.web.autoresizingMask = NSViewNotSizable;
    [self addSubview:self.web];
    [self updateDocument];
    [self.window makeFirstResponder:self.superview];
}

- (void)userContentController:(WKUserContentController *)controller
      didReceiveScriptMessage:(WKScriptMessage *)message {
    if (!self.report || message.webView != self.web || !message.frameInfo.isMainFrame ||
        ![message.body isKindOfClass:NSDictionary.class]) return;
    // Only the fixed outer document can report data for the host to display.
    // The model's opaque-origin subframe has no native commands.
    NSDictionary *body = message.body;
    NSNumber *height = body[@"height"];
    NSString *state = body[@"state"];
    NSNumber *error = body[@"error"];
    double h = [height isKindOfClass:NSNumber.class] ? height.doubleValue : 0;
    if (!isfinite(h) || h < 1 || h > 100000) h = 0;
    if (h > 0) {
        self.contentHeight = h;
        [self updateDocument];
    }
    NSData *data = [state isKindOfClass:NSString.class] && state.length <= 16384
        ? [state dataUsingEncoding:NSUTF8StringEncoding] : nil;
    if (data.length > 16384) data = nil;
    self.report(self.context, h, data.bytes, data.length,
                [error isKindOfClass:NSNumber.class] && error.boolValue ? 1 : 0);
    NSString *suggestion = body[@"followUp"];
    if (!self.hidden && [suggestion isKindOfClass:NSString.class] && suggestion.length <= 16384) {
        NSData *json = [suggestion dataUsingEncoding:NSUTF8StringEncoding];
        if (json.length > 0 && json.length <= 16384) {
            // Keep the review UI in GPUI, outside the untrusted document.
            [self.panel close];
            self.report(self.context, 0, json.bytes, json.length, 3);
        }
    }
}

- (void)webViewWebContentProcessDidTerminate:(WKWebView *)webView {
    if (self.report) self.report(self.context, 0, NULL, 0, 2);
}

- (void)webView:(WKWebView *)webView didFailProvisionalNavigation:(WKNavigation *)navigation
      withError:(NSError *)error {
    if (error.code != NSURLErrorCancelled && self.report)
        self.report(self.context, 0, NULL, 0, 2);
}

- (void)webView:(WKWebView *)webView decidePolicyForNavigationAction:(WKNavigationAction *)action
    decisionHandler:(void (^)(WKNavigationActionPolicy))reply {
    NSString *url = action.request.URL.absoluteString;
    BOOL internal = [url isEqualToString:@"about:blank"] || [url isEqualToString:@"about:srcdoc"];
    reply(action.targetFrame && internal && action.navigationType == WKNavigationTypeOther &&
          !action.shouldPerformDownload ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}

- (WKWebView *)webView:(WKWebView *)webView createWebViewWithConfiguration:(WKWebViewConfiguration *)config
    forNavigationAction:(WKNavigationAction *)action windowFeatures:(WKWindowFeatures *)features {
    return nil;
}

- (void)webView:(WKWebView *)webView runOpenPanelWithParameters:(WKOpenPanelParameters *)parameters
    initiatedByFrame:(WKFrameInfo *)frame completionHandler:(void (^)(NSArray<NSURL *> *))reply {
    reply(nil);
}

- (void)webView:(WKWebView *)webView requestMediaCapturePermissionForOrigin:(WKSecurityOrigin *)origin
    initiatedByFrame:(WKFrameInfo *)frame type:(WKMediaCaptureType)type
    decisionHandler:(void (^)(WKPermissionDecision))reply {
    reply(WKPermissionDecisionDeny);
}

- (void)webView:(WKWebView *)webView runJavaScriptAlertPanelWithMessage:(NSString *)message
    initiatedByFrame:(WKFrameInfo *)frame completionHandler:(void (^)(void))reply {
    reply();
}
- (void)webView:(WKWebView *)webView runJavaScriptConfirmPanelWithMessage:(NSString *)message
    initiatedByFrame:(WKFrameInfo *)frame completionHandler:(void (^)(BOOL))reply {
    reply(NO);
}
- (void)webView:(WKWebView *)webView runJavaScriptTextInputPanelWithPrompt:(NSString *)prompt
    defaultText:(NSString *)text initiatedByFrame:(WKFrameInfo *)frame
    completionHandler:(void (^)(NSString *))reply {
    reply(nil);
}
@end

void *vibra_visual_create(const uint8_t *bytes, size_t size, void *context, VibraVisualUpdate report,
                          bool inline_chat) {
    @autoreleasepool {
        if (!NSThread.isMainThread || !bytes || !size || !report) return NULL;
        NSString *html = [[NSString alloc] initWithBytes:bytes length:size encoding:NSUTF8StringEncoding];
        if (!html) return NULL;
        VibraVisual *view = [[VibraVisual alloc] initWithFrame:NSMakeRect(0, 0, 640, 300)];
        @try {
            view.hidden = YES;
            view.wantsLayer = YES;
            view.layer.masksToBounds = YES;
            view.context = context;
            view.report = report;
            view.inlineChat = inline_chat;
            WKWebViewConfiguration *config = [[WKWebViewConfiguration alloc] init];
            config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
            config.preferences.javaScriptCanOpenWindowsAutomatically = NO;
            config.mediaTypesRequiringUserActionForPlayback = WKAudiovisualMediaTypeAll;
            view.web = [[VibraVisualWebView alloc] initWithFrame:view.bounds configuration:config];
            if (!view.web) return NULL;
            view.web.navigationDelegate = view;
            view.web.UIDelegate = view;
            view.web.allowsLinkPreview = NO;
            view.web.allowsBackForwardNavigationGestures = NO;
            [view.web.configuration.userContentController addScriptMessageHandler:view name:@"vibraVisual"];
            [view addSubview:view.web];
            // A click in the rest of the GPUI window must give keyboard input
            // back to the terminal or composer immediately.
            __weak VibraVisual *weakView = view;
            view.eventMonitor = [NSEvent addLocalMonitorForEventsMatchingMask:
                NSEventMaskLeftMouseDown | NSEventMaskRightMouseDown | NSEventMaskKeyDown
                handler:^NSEvent *(NSEvent *event) {
                VibraVisual *v = weakView;
                if (event.type == NSEventTypeKeyDown) {
                    if (!v || v.hidden) return event;
                    if (event.keyCode == 53) {
                        if (v.panel && event.window == v.panel) {
                            [v.panel close];
                            return nil;
                        }
                        // Escape leaves web content without cancelling a turn.
                        if (event.window == v.window && !v.inlineChat && [v returnFocus]) return nil;
                    }
                    // Let Vibra handle pane and tab shortcuts after a click
                    // in WebKit. Keep editing shortcuts in the web document.
                    if (!v.inlineChat && event.window == v.window &&
                        (event.modifierFlags & NSEventModifierFlagCommand)) {
                        NSString *key = event.charactersIgnoringModifiers.lowercaseString;
                        BOOL plainCommand = !(event.modifierFlags & (NSEventModifierFlagOption |
                            NSEventModifierFlagShift | NSEventModifierFlagControl));
                        if ([key isEqualToString:@"w"] || [key isEqualToString:@"d"] ||
                            (plainCommand && ([key isEqualToString:@"s"] || [key isEqualToString:@"r"])) ||
                            ([key isEqualToString:@"a"] && (event.modifierFlags & NSEventModifierFlagShift)))
                            [v returnFocus];
                    }
                    return event;
                }
                if (v && !v.hidden && event.window == v.window && !v.panel) {
                    if (!NSPointInRect([v convertPoint:event.locationInWindow fromView:nil], v.bounds))
                        [v returnFocus];
                    else if (!v.inlineChat && v.report)
                        // WebKit receives this click instead of the GPUI pane.
                        v.report(v.context, 0, NULL, 0, 4);
                }
                return event;
            }];
            if (![view.web loadHTMLString:html baseURL:nil]) {
                [view tearDown];
                return NULL;
            }
            return (__bridge_retained void *)view;
        } @catch (NSException *exception) {
            [view tearDown];
            return NULL;
        }
    }
}

void vibra_visual_place(void *handle, void *parent, VibraVisualRect full, VibraVisualRect clip,
                        double radius) {
    VibraVisual *view = (__bridge VibraVisual *)handle;
    NSView *host = (__bridge NSView *)parent;
    if (!host || clip.width <= 0 || clip.height <= 0) {
        [view hide];
        return;
    }
    if (view.superview != host) {
        [view removeFromSuperview];
        [host addSubview:view];
    }
    CGFloat y = host.isFlipped ? clip.y : NSHeight(host.bounds) - clip.y - clip.height;
    view.frame = NSMakeRect(clip.x, y, clip.width, clip.height);
    // WebKit draws above the Metal canvas. Match the frame's inside edge
    // on the native clipping layer, including after moving into a split.
    if (view.layer.cornerRadius != radius) view.layer.cornerRadius = radius;
    view.documentFrame = NSMakeRect(full.x - clip.x, full.y - clip.y, full.width, full.height);
    [view updateDocument];
    view.hidden = NO;
}

@interface VibraArtifactMenuTarget : NSObject
@property(nonatomic) NSInteger choice;
@end

@implementation VibraArtifactMenuTarget
- (void)choose:(NSMenuItem *)sender {
    self.choice = sender.tag;
}
@end

void vibra_artifact_menu(void *parent, VibraVisualRect anchor, const uint8_t *bytes,
                         size_t length, void *context, VibraMenuChoice done) {
    __weak NSView *weakHost = (__bridge NSView *)parent;
    NSData *data = [NSData dataWithBytes:bytes length:length];
    // The popup uses a nested event loop. Start after the GPUI click has
    // returned, keeping only a weak reference to the originating window.
    dispatch_async(dispatch_get_main_queue(), ^{
        VibraArtifactMenuTarget *target = [VibraArtifactMenuTarget new];
        target.choice = -1;
        @try {
            NSView *host = weakHost;
            if (!host.window.isVisible) return;
            NSArray *entries = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
            NSMenu *menu = [NSMenu new];
            menu.autoenablesItems = NO;
            for (NSUInteger i = 0; i < entries.count; i++) {
                NSDictionary *entry = entries[i];
                NSString *title = entry[@"title"];
                if (!title.length) {
                    [menu addItem:NSMenuItem.separatorItem];
                    continue;
                }
                NSString *key = entry[@"key"];
                NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:title
                    action:@selector(choose:) keyEquivalent:key.lowercaseString];
                if (key.length) {
                    item.keyEquivalentModifierMask = NSEventModifierFlagCommand |
                        ([key isEqual:key.lowercaseString] ? 0 : NSEventModifierFlagShift);
                }
                if (@available(macOS 11.0, *)) {
                    item.image = [NSImage imageWithSystemSymbolName:entry[@"symbol"]
                                           accessibilityDescription:nil];
                }
                item.target = target;
                item.tag = i;
                [menu addItem:item];
            }
            CGFloat x = MAX(4, anchor.x + anchor.width - menu.size.width);
            CGFloat y = anchor.y + anchor.height + 5;
            NSPoint point = NSMakePoint(x, host.isFlipped ? y : NSHeight(host.bounds) - y);
            [menu popUpMenuPositioningItem:nil atLocation:point inView:host];
        } @finally {
            done(context, (int)target.choice);
        }
    });
}

void vibra_visual_expand(void *handle, bool wide) {
    VibraVisual *view = (__bridge VibraVisual *)handle;
    NSWindow *owner = view.window;
    if (view.panel || !owner || view.hidden) return;
    NSRect visible = (owner.screen ?: NSScreen.mainScreen).visibleFrame;
    CGFloat w = MIN(wide ? 1060.0 : 860.0, NSWidth(visible) - 48);
    CGFloat h = MIN(820., NSHeight(visible) - 96);
    if (w < 180 || h < 140) return;
    NSRect frame = NSMakeRect(NSMidX(visible) - w / 2, NSMidY(visible) - h / 2, w, h);
    VibraVisualPanel *panel = [[VibraVisualPanel alloc] initWithContentRect:frame
        styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskResizable
        backing:NSBackingStoreBuffered defer:NO];
    panel.releasedWhenClosed = NO;
    panel.title = view.inlineChat ? @"Visualization" : @"Artifact";
    panel.minSize = NSMakeSize(300, 220);
    panel.delegate = view;
    panel.collectionBehavior = NSWindowCollectionBehaviorFullScreenAuxiliary;
    view.panel = panel;
    [view.web removeFromSuperview];
    view.web.scrollParent = nil;
    view.web.frame = panel.contentView.bounds;
    view.web.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    [panel.contentView addSubview:view.web];
    [owner addChildWindow:panel ordered:NSWindowAbove];
    [panel makeKeyAndOrderFront:nil];
}

void vibra_visual_hide(void *handle) {
    [(__bridge VibraVisual *)handle hide];
}

void vibra_visual_destroy(void *handle) {
    VibraVisual *view = (__bridge_transfer VibraVisual *)handle;
    [view tearDown];
}
