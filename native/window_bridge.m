#import <AppKit/AppKit.h>

#include "window_bridge.h"

void vibra_restore_window_frame(void *view) {
    @autoreleasepool {
        NSWindow *window = ((__bridge NSView *)view).window;
        if (window == nil) {
            return;
        }

        // Keep native screen coordinates throughout, including on secondary displays.
        NSString *name = @"VibraMainWindow";
        [window setFrameUsingName:name];

        // The full display frame includes the Dock and menu bar. Fit the restored
        // window in the usable area, also handling a removed or smaller display.
        NSScreen *screen = window.screen ?: NSScreen.mainScreen;
        if (screen != nil) {
            NSRect visible = screen.visibleFrame;
            NSRect frame = window.frame;
            frame.size.width = MIN(frame.size.width, visible.size.width);
            frame.size.height = MIN(frame.size.height, visible.size.height);
            frame.origin.x =
                MAX(NSMinX(visible), MIN(frame.origin.x, NSMaxX(visible) - frame.size.width));
            frame.origin.y =
                MAX(NSMinY(visible), MIN(frame.origin.y, NSMaxY(visible) - frame.size.height));
            [window setFrame:frame display:NO];
        }

        [window saveFrameUsingName:name];
        [window setFrameAutosaveName:name];
    }
}

void vibra_start_window_drag(void) {
    @autoreleasepool {
        NSEvent *event = NSApp.currentEvent;
        if (event == nil || event.type != NSEventTypeLeftMouseDown) {
            return;
        }

        NSWindow *window = event.window ?: NSApp.keyWindow;
        if (window == nil) {
            return;
        }

        [window performWindowDragWithEvent:event];
    }
}

// The class is looked up at run time: Vibra still runs on macOS 14 and 15,
// where it does not exist.
static Class glass_effect_class(void) { return NSClassFromString(@"NSGlassEffectView"); }

bool vibra_native_glass_available(void) { return glass_effect_class() != Nil; }

void vibra_set_window_glass(void *view, bool enabled, double red, double green, double blue,
                            double alpha, double corner_radius) {
    @autoreleasepool {
        NSView *gpui_view = (__bridge NSView *)view;
        NSView *content = gpui_view.window.contentView ?: gpui_view.superview;
        if (content == nil) {
            return;
        }

        NSUserInterfaceItemIdentifier identifier = @"VibraWindowGlass";
        NSView *glass = nil;
        for (NSView *subview in content.subviews) {
            if ([subview.identifier isEqualToString:identifier]) {
                glass = subview;
                break;
            }
        }

        Class glass_class = glass_effect_class();
        if (!enabled || glass_class == Nil) {
            [glass removeFromSuperview];
            return;
        }

        if (glass == nil) {
            glass = [[glass_class alloc] initWithFrame:content.bounds];
            glass.identifier = identifier;
            glass.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
            // Below every sibling, GPUI's Metal view included, so the
            // workspace paints over the glass.
            [content addSubview:glass positioned:NSWindowBelow relativeTo:nil];
        }

        // Glass follows only dark palettes, whatever the system appearance.
        glass.appearance = [NSAppearance appearanceNamed:NSAppearanceNameDarkAqua];
        // Set through key-value coding so the class is never named at compile
        // time, which would need macOS 26 to link.
        [glass setValue:[NSColor colorWithSRGBRed:red green:green blue:blue alpha:alpha]
                 forKey:@"tintColor"];
        [glass setValue:@(corner_radius) forKey:@"cornerRadius"];
    }
}
