// Protocol-only integration test. No window, navigation to a website, or input
// automation. Feed the actual generated document to the app's WebKit bridge.
#import <AppKit/AppKit.h>
#include "visualize_bridge.h"

typedef struct {
    bool accepted;
    bool failed;
} Probe;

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

int main(void) {
    @autoreleasepool {
        [NSApplication.sharedApplication setActivationPolicy:NSApplicationActivationPolicyProhibited];
        NSData *input = NSFileHandle.fileHandleWithStandardInput.readDataToEndOfFile;
        Probe probe = {0};
        void *view = vibra_visual_create(input.bytes, input.length, &probe, report, true);
        if (!view) return 1;
        NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:12.0];
        while (!probe.failed && !probe.accepted && deadline.timeIntervalSinceNow > 0) {
            [NSRunLoop.currentRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.025]];
        }
        vibra_visual_destroy(view);
        if (!probe.accepted) fprintf(stderr, "No valid widget state received\n");
        return probe.accepted && !probe.failed ? 0 : 2;
    }
}
