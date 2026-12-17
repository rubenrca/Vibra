#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    double x, y, width, height;
} VibraVisualRect;

// Main thread only. Status 0 reports metrics, 1 a content error, 2 process
// loss, and 3 a proposed question for review by the user.
// The callback may copy the UTF-8 JSON bytes. It must not retain the pointer.
typedef void (*VibraVisualUpdate)(void *, double, const uint8_t *, size_t, int);
void *vibra_visual_create(const uint8_t *, size_t, void *, VibraVisualUpdate, bool);
void vibra_visual_place(void *, void *, VibraVisualRect, VibraVisualRect);
void vibra_visual_expand(void *, bool);
void vibra_visual_hide(void *);
void vibra_visual_destroy(void *);
