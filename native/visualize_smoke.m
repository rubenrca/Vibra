// Protocol-only integration test. No window, navigation to a website, or input
// automation. Feed the actual generated document to the app's WebKit bridge.
#import <AppKit/AppKit.h>
#include "visualize_bridge.h"

typedef struct {
    bool accepted;
    bool failed;
    bool menuCancelled;
} Probe;

static void menuResult(void *context, int choice) {
    Probe *probe = context;
    if (choice != -1 || probe->menuCancelled) probe->failed = true;
    probe->menuCancelled = true;
}

static void report(void *context, double height, const uint8_t *bytes, size_t size, int status) {
    Probe *probe = context;
    if (status != 0) {
        fprintf(stderr, "WebKit returned error %d\n", status);
        probe->failed = true;
        return;
    }
    if (!bytes || !size) return;
    NSData *data = [NSData dataWithBytes:bytes length:size];
    NSDictionary *result = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
    if ([result[@"modelContent"] isEqual:@"ready"] && [result[@"privateContent"] isEqual:@42]) {
        probe->accepted = true;
    } else {
        fprintf(stderr, "An untrusted or unexpected message reached the bridge\n");
        probe->failed = true;
    }
}

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        [NSApplication.sharedApplication setActivationPolicy:NSApplicationActivationPolicyProhibited];
        NSData *input = NSFileHandle.fileHandleWithStandardInput.readDataToEndOfFile;
        Probe probe = {0};
        // The originating window can disappear before deferred menu tracking
        // starts. Exercise the cancellation callback without opening a menu.
        vibra_artifact_menu(NULL, (VibraVisualRect){0}, (const uint8_t *)"[]", 2,
                            &probe, menuResult);
        if (probe.menuCancelled) return 3;
        void *view = vibra_visual_create(input.bytes, input.length, &probe, report, argc == 1);
        if (!view) return 1;
        NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:12.0];
        while (!probe.failed && (!probe.accepted || !probe.menuCancelled) &&
               deadline.timeIntervalSinceNow > 0) {
            [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.025]];
        }
        vibra_visual_destroy(view);
        if (!probe.accepted) fprintf(stderr, "No valid widget state received\n");
        if (!probe.menuCancelled) fprintf(stderr, "No menu cancellation received\n");
        return probe.accepted && probe.menuCancelled && !probe.failed ? 0 : 2;
    }
}
