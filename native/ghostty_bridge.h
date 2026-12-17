#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
typedef void (*VgEvent)(void *, int, const uint8_t *, size_t);
typedef struct {
    uint16_t columns, rows, cursor_x, cursor_y;
    uint8_t cursor_visible, cursor_blinking, cursor_style, kitty;
    uint64_t history, offset;
    uint32_t modes, painted_cells;
} VgInfo;
typedef struct {
    uint8_t foreground[3], background[3], underline_color[3];
    uint8_t bold, italic, underline, strikeout, hidden, wide_spacer, selected;
} VgCell;
typedef void (*VgPaint)(
    void *, uint16_t, uint16_t, const VgCell *, const uint8_t *, size_t, const uint8_t *, size_t);
typedef struct {
    uint64_t generation;
    uint32_t layer;
    int32_t z, column, row;
    uint32_t offset[2], size[2], source[4];
    uint32_t width, height, format;
} VgImage;
typedef void (*VgPaintImage)(void *, const VgImage *, const uint8_t *, size_t);
typedef bool (*VgDecodePng)(const uint8_t *, size_t, void *);
void vg_install_png_decoder(VgDecodePng);
bool vg_png_pixels(void *, uint32_t, uint32_t, const uint8_t *, size_t);
void vg_images(void *, VgPaintImage, void *);
void *vg_new(uint16_t, uint16_t, VgEvent, void *);
void vg_free(void *);
void vg_feed(void *, const uint8_t *, size_t);
int vg_resize(void *, uint16_t, uint16_t, uint32_t, uint32_t);
int vg_palette(void *, const uint8_t *);
int vg_snapshot(void *, VgInfo *, VgPaint, void *, int);
void vg_scroll(void *, int64_t);
int vg_clear_history(void *);
int vg_select(void *, int, int, uint16_t, uint16_t, int);
int vg_search(void *, const uint8_t *, size_t, int);
/* 0 = no match, 1 = match, 2 = more candidates to inspect, <0 = error. */
int vg_search_step(void *, const uint8_t *, size_t, int, int);
/* 0 = success; empty text leaves *out NULL. Free *out with vg_buffer_free. */
int vg_text(void *, uint8_t **, size_t *, int);
void vg_buffer_free(uint8_t *, size_t);

/* Same contract as vg_text. */
int vg_recent_text(void *, uint8_t **, size_t *, size_t);
