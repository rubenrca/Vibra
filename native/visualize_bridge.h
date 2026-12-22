#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    double x, y, width, height;
} VibraVisualRect;

// Main thread only. Status 0 reports metrics, 1 a content error, 2 process
// loss, 3 a proposed question for review, and 4 a native pointer press.
// The callback may copy the UTF-8 JSON bytes. It must not retain the pointer.
typedef void (*VibraVisualUpdate)(void *, double, const uint8_t *, size_t, int);
void *vibra_visual_create(const uint8_t *, size_t, void *, VibraVisualUpdate, bool);
void vibra_visual_place(void *, void *, VibraVisualRect, VibraVisualRect, double radius);
void vibra_visual_expand(void *, bool);
void vibra_visual_hide(void *);
void vibra_visual_destroy(void *);

// The host supplies trusted toolbar commands. Report a single index, or
// -1 for cancellation, after the AppKit menu tracking loop has finished.
typedef void (*VibraMenuChoice)(void *, int);
void vibra_artifact_menu(void *, VibraVisualRect, const uint8_t *, size_t,
                         void *, VibraMenuChoice);
