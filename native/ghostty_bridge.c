// The unstable upstream ABI stays inside this translation unit. Rust only sees
// the small fixed-layout ABI in ghostty_bridge.h. All access is serialized there.
#include "ghostty_bridge.h"
#include <ghostty/vt.h>
#include <stdlib.h>
#include <string.h>

#define VG_MAX_CLIPBOARD_BYTES (1024u * 1024u)
#define VG_MAX_NOTIFICATION_BYTES 4096u
_Static_assert(sizeof(GhosttyColorRgb) == 3, "RGB ABI must match the Rust bridge");
#define TRY(expr) \
    do { \
        GhosttyResult r_ = (expr); \
        if (r_ != GHOSTTY_SUCCESS) \
            return (int)r_; \
    } while (0)

typedef struct {
    GhosttyTerminal term;
    GhosttyRenderState render;
    GhosttyRenderStateImageIterator images;
    GhosttySelectionGesture gesture;
    GhosttySearch search;
    VgEvent event;
    void *userdata;
    bool rectangle;
    bool capture_reply;
    uint8_t reply[256];
    size_t reply_len;
    uint64_t content_generation;
    uint64_t search_generation;
    size_t search_scanned;
    size_t search_total;
    size_t search_cursor;
    size_t search_last;
    bool search_last_valid;
    bool search_index_ready;
    GhosttySelection *search_matches;
    bool search_pending;
} VgTerminal;

static void write_pty(GhosttyTerminal t, void *u, const uint8_t *p, size_t n) {
    (void)t;
    VgTerminal *v = u;
    if (v->capture_reply) {
        if (n <= sizeof(v->reply) - v->reply_len) {
            memcpy(v->reply + v->reply_len, p, n);
            v->reply_len += n;
        }
        return;
    }
    v->event(v->userdata, 0, p, n);
}

static void bell(GhosttyTerminal t, void *u) {
    (void)t;
    VgTerminal *v = u;
    v->event(v->userdata, 1, NULL, 0);
}

static void title(GhosttyTerminal t, void *u) {
    VgTerminal *v = u;
    GhosttyString s = {0};
    if (ghostty_terminal_get(t, GHOSTTY_TERMINAL_DATA_TITLE, &s) == GHOSTTY_SUCCESS)
        v->event(v->userdata, 2, s.ptr, s.len);
}

static void clipboard_write(GhosttyTerminal t, void *u, const GhosttyClipboardWrite *write) {
    (void)t;
    VgTerminal *v = u;
    GhosttyClipboardWriteReply reply = GHOSTTY_INIT_SIZED(GhosttyClipboardWriteReply);
    reply.result = GHOSTTY_CLIPBOARD_WRITE_RESULT_UNSUPPORTED;
    if (write->contents_len == 0) {
        v->event(v->userdata, 3, NULL, 0);
        reply.result = GHOSTTY_CLIPBOARD_WRITE_RESULT_SUCCESS;
    }
    for (size_t i = 0; i < write->contents_len; ++i) {
        GhosttyClipboardContent c = write->contents[i];
        if (c.mime.len >= 10 && memcmp(c.mime.ptr, "text/plain", 10) == 0 &&
            (c.mime.len == 10 || c.mime.ptr[10] == ';') && c.data.len <= VG_MAX_CLIPBOARD_BYTES) {
            v->event(v->userdata, 3, c.data.ptr, c.data.len);
            reply.result = GHOSTTY_CLIPBOARD_WRITE_RESULT_SUCCESS;
            break;
        }
    }
    write->reply(write, &reply);
}

// Event 5 carries a 4-byte little-endian title length, the title, then the body.
static void desktop_notification(GhosttyTerminal t, void *u,
                                 const GhosttyTerminalDesktopNotification *n) {
    (void)t;
    VgTerminal *v = u;
    if (n->size < offsetof(GhosttyTerminalDesktopNotification, body) + sizeof(n->body))
        return;
    size_t title_len = n->title.len, body_len = n->body.len;
    if (title_len > VG_MAX_NOTIFICATION_BYTES || body_len > VG_MAX_NOTIFICATION_BYTES)
        return;
    uint8_t *data = malloc(4 + title_len + body_len);
    if (!data)
        return;
    for (int i = 0; i < 4; ++i)
        data[i] = (uint8_t)(title_len >> (8 * i));
    if (title_len)
        memcpy(data + 4, n->title.ptr, title_len);
    if (body_len)
        memcpy(data + 4 + title_len, n->body.ptr, body_len);
    v->event(v->userdata, 5, data, 4 + title_len + body_len);
    free(data);
}

// Event 6 carries the OSC 9;4 state and its percentage (-1 when omitted).
static void progress_report(GhosttyTerminal t, void *u, const GhosttyTerminalProgressReport *r) {
    (void)t;
    VgTerminal *v = u;
    if (r->size < offsetof(GhosttyTerminalProgressReport, progress) + sizeof(r->progress))
        return;
    uint8_t data[2] = {(uint8_t)r->state, (uint8_t)r->progress};
    v->event(v->userdata, 6, data, sizeof(data));
}

// Render a denial while the borrowed request is valid, but retain its bytes.
// OSC 52's empty response gives us the exact destination and terminator. Rust
// owns that template and fills it only after the existing UI grants consent.
// No borrowed request survives this callback and the VT parser never blocks.
static void clipboard_read(GhosttyTerminal t, void *u, const GhosttyClipboardRead *read) {
    (void)t;
    VgTerminal *v = u;
    GhosttyClipboardReadReply reply = GHOSTTY_INIT_SIZED(GhosttyClipboardReadReply);
    reply.result = GHOSTTY_CLIPBOARD_READ_RESULT_DENIED;
    v->reply_len = 0;
    v->capture_reply = true;
    read->reply(read, &reply);
    v->capture_reply = false;
    bool osc52 = v->reply_len >= 7 && memcmp(v->reply, "\x1b]52;", 5) == 0;
    // Other clipboard protocols retain their explicit denial; no data is read.
    v->event(v->userdata, osc52 ? 4 : 0, v->reply, v->reply_len);
}

void vg_free(void *p) {
    VgTerminal *v = p;
    if (!v)
        return;
    free(v->search_matches);
    if (v->search)
        ghostty_search_free(v->search);
    if (v->gesture)
        ghostty_selection_gesture_free(v->gesture, v->term);
    if (v->images)
        ghostty_render_state_image_iterator_free(v->images);
    if (v->render)
        ghostty_render_state_free(v->render);
    if (v->term)
        ghostty_terminal_free(v->term);
    free(v);
}

void *vg_new(uint16_t cols, uint16_t rows, VgEvent event, void *userdata) {
    VgTerminal *v = calloc(1, sizeof(*v));
    if (!v)
        return NULL;
    v->event = event;
    v->userdata = userdata;
    if (ghostty_terminal_new(NULL, &v->term, cols, rows) != GHOSTTY_SUCCESS ||
        ghostty_render_state_new(NULL, &v->render) != GHOSTTY_SUCCESS ||
        ghostty_selection_gesture_new(NULL, &v->gesture) != GHOSTTY_SUCCESS ||
        ghostty_search_new(NULL, &v->search, v->term) != GHOSTTY_SUCCESS)
        goto fail;
    if (ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_USERDATA, v) != GHOSTTY_SUCCESS ||
        ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_WRITE_PTY, write_pty) !=
            GHOSTTY_SUCCESS ||
        ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_BELL, bell) != GHOSTTY_SUCCESS ||
        ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_TITLE_CHANGED, title) != GHOSTTY_SUCCESS)
        goto fail;
    if (ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_CLIPBOARD_WRITE, clipboard_write) !=
        GHOSTTY_SUCCESS)
        goto fail;
    if (ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_CLIPBOARD_READ, clipboard_read) !=
        GHOSTTY_SUCCESS)
        goto fail;
    if (ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_DESKTOP_NOTIFICATION,
                             desktop_notification) != GHOSTTY_SUCCESS ||
        ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_PROGRESS_REPORT, progress_report) !=
            GHOSTTY_SUCCESS)
        goto fail;
    GhosttyString name = {(const uint8_t *)"xterm-256color", 14};
    if (ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_TERMINFO_NAME, &name) != GHOSTTY_SUCCESS)
        goto fail;
    size_t history_bytes = 64u * 1024u * 1024u, history_lines = 10000;
    // Only pixels sent through the PTY. An escape sequence must not give
    // a program a file reader, temporary-file deletion or shared memory.
    uint64_t image_limit = 32u * 1024u * 1024u;
    bool disabled = false;
    if (ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES, &history_bytes) !=
            GHOSTTY_SUCCESS ||
        ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES, &history_lines) !=
            GHOSTTY_SUCCESS ||
        ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_KITTY_IMAGE_MEDIUM_FILE, &disabled) != GHOSTTY_SUCCESS ||
        ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_KITTY_IMAGE_MEDIUM_TEMP_FILE, NULL) != GHOSTTY_SUCCESS ||
        ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_KITTY_IMAGE_MEDIUM_SHARED_MEM, &disabled) != GHOSTTY_SUCCESS ||
        ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_KITTY_IMAGE_STORAGE_LIMIT, &image_limit) != GHOSTTY_SUCCESS ||
        ghostty_render_state_image_iterator_new(NULL, &v->images) != GHOSTTY_SUCCESS)
        goto fail;
    return v;
fail:
    vg_free(v);
    return NULL;
}

// Keep the Ghostty allocator and its image ABI on this side of the bridge.
typedef struct {
    const GhosttyAllocator *allocator;
    GhosttySysImage *out;
} VgPng;
static VgDecodePng decode_png;

static bool vg_decode_png(void *user, const GhosttyAllocator *allocator,
                          const uint8_t *bytes, size_t len, GhosttySysImage *out) {
    (void)user;
    VgPng target = {allocator, out};
    return out && decode_png && decode_png(bytes, len, &target);
}

void vg_install_png_decoder(VgDecodePng decode) {
    decode_png = decode;
    GhosttySysDecodePngFn callback = vg_decode_png;
    ghostty_sys_set(GHOSTTY_SYS_OPT_DECODE_PNG, (const void *)callback);
}

bool vg_png_pixels(void *p, uint32_t width, uint32_t height, const uint8_t *rgba, size_t len) {
    VgPng *target = p;
    if (!target || !rgba || !width || !height || width > 8192 || height > 8192 ||
        len > 32 * 1024 * 1024 || len != (size_t)width * height * 4) return false;
    uint8_t *data = ghostty_alloc(target->allocator, len);
    if (!data) return false;
    memcpy(data, rgba, len);
    *target->out = (GhosttySysImage){
        .width = width, .height = height, .data = data, .data_len = len
    };
    return true;
}

// Called after vg_snapshot while the engine lock is held. Use the resolved
// render list, which includes Unicode placeholders and clipped placements.
void vg_images(void *p, VgPaintImage paint, void *userdata) {
    VgTerminal *v = p;
    GhosttyKittyGraphics storage = NULL;
    if (ghostty_terminal_get(v->term, GHOSTTY_TERMINAL_DATA_KITTY_GRAPHICS, &storage) != GHOSTTY_SUCCESS ||
        !storage || ghostty_render_state_get(v->render, GHOSTTY_RENDER_STATE_DATA_IMAGE_ITERATOR,
                                            &v->images) != GHOSTTY_SUCCESS)
        return;
    for (int i = 0; i < 512 && ghostty_render_state_image_iterator_next(v->images); ++i) {
        VgImage out = {0};
        uint32_t id;
        GhosttyImageProtocol protocol;
        GhosttyRenderStateImageLayer layer;
#define PLACEMENT(field, target) \
        if (ghostty_render_state_image_get(v->images, GHOSTTY_RENDER_STATE_IMAGE_DATA_##field, \
                                            &(target)) != GHOSTTY_SUCCESS) continue
        PLACEMENT(PROTOCOL, protocol);
        if (protocol != GHOSTTY_IMAGE_PROTOCOL_KITTY) continue;
        PLACEMENT(IMAGE_ID, id);
        PLACEMENT(IMAGE_GENERATION, out.generation);
        PLACEMENT(LAYER, layer);
        out.layer = (uint32_t)layer;
        PLACEMENT(Z, out.z);
        PLACEMENT(VIEWPORT_COL, out.column);
        PLACEMENT(VIEWPORT_ROW, out.row);
        PLACEMENT(CELL_OFFSET_X, out.offset[0]);
        PLACEMENT(CELL_OFFSET_Y, out.offset[1]);
        PLACEMENT(PIXEL_WIDTH, out.size[0]);
        PLACEMENT(PIXEL_HEIGHT, out.size[1]);
        PLACEMENT(SOURCE_X, out.source[0]);
        PLACEMENT(SOURCE_Y, out.source[1]);
        PLACEMENT(SOURCE_WIDTH, out.source[2]);
        PLACEMENT(SOURCE_HEIGHT, out.source[3]);
#undef PLACEMENT
        GhosttyKittyGraphicsImage image = ghostty_kitty_graphics_image(storage, id);
        if (!image) continue;
        GhosttyKittyImageFormat format;
        const uint8_t *pixels = NULL;
        size_t length = 0;
#define BITMAP(field, target) \
        if (ghostty_kitty_graphics_image_get(image, GHOSTTY_KITTY_IMAGE_DATA_##field, \
                                             &(target)) != GHOSTTY_SUCCESS) continue
        BITMAP(WIDTH, out.width);
        BITMAP(HEIGHT, out.height);
        BITMAP(FORMAT, format);
        BITMAP(DATA_PTR, pixels);
        BITMAP(DATA_LEN, length);
#undef BITMAP
        out.format = (uint32_t)format;
        if (pixels && length)
            paint(userdata, &out, pixels, length);
    }
}

void vg_feed(void *p, const uint8_t *s, size_t n) {
    VgTerminal *v = p;
    ghostty_terminal_vt_write(v->term, s, n);
    if (n)
        ++v->content_generation;
}

int vg_resize(void *p, uint16_t c, uint16_t r, uint32_t w, uint32_t h) {
    VgTerminal *v = p;
    GhosttyResult result = ghostty_terminal_resize(v->term, c, r, w, h);
    if (result == GHOSTTY_SUCCESS)
        ++v->content_generation;
    return result;
}

int vg_palette(void *p, const uint8_t *rgb) {
    VgTerminal *v = p;
    TRY(ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_COLOR_PALETTE, rgb));
    TRY(ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_COLOR_FOREGROUND, rgb + 256 * 3));
    TRY(ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_COLOR_BACKGROUND, rgb + 257 * 3));
    TRY(ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_COLOR_CURSOR, rgb + 258 * 3));
    ++v->content_generation;
    return 0;
}

static bool mode(VgTerminal *v, uint16_t n) {
    GhosttyTerminalModeConfig c = {ghostty_mode_new(n, false), false};
    return ghostty_terminal_get(v->term, GHOSTTY_TERMINAL_DATA_MODE, &c) == GHOSTTY_SUCCESS &&
        c.value;
}

int vg_snapshot(void *p, VgInfo *info, VgPaint paint, void *userdata, int force) {
    VgTerminal *v = p;
    info->painted_cells = 0;
    TRY(ghostty_render_state_update(v->render, v->term));
    TRY(ghostty_terminal_get(v->term, GHOSTTY_TERMINAL_DATA_COLS, &info->columns));
    TRY(ghostty_terminal_get(v->term, GHOSTTY_TERMINAL_DATA_ROWS, &info->rows));
    GhosttyTerminalScrollbar bar = {0};
    TRY(ghostty_terminal_get(v->term, GHOSTTY_TERMINAL_DATA_SCROLLBAR, &bar));
    info->history = bar.total > bar.len ? bar.total - bar.len : 0;
    info->offset = info->history > bar.offset ? info->history - bar.offset : 0;
    GhosttyRenderStateCursor cursor = GHOSTTY_INIT_SIZED(GhosttyRenderStateCursor);
    TRY(ghostty_render_state_get(v->render, GHOSTTY_RENDER_STATE_DATA_CURSOR, &cursor));
    info->cursor_visible = cursor.viewport_has_value && cursor.visible;
    info->cursor_x = cursor.viewport_has_value ? cursor.viewport_x : 0;
    info->cursor_y = cursor.viewport_has_value ? cursor.viewport_y : 0;
    info->cursor_style = (uint8_t)cursor.visual_style;
    info->cursor_blinking = cursor.blinking;
    TRY(ghostty_terminal_get(v->term, GHOSTTY_TERMINAL_DATA_KITTY_KEYBOARD_FLAGS, &info->kitty));
    const uint16_t modes[] = {1, 2004, 1049, 1007, 1004, 1000, 1002, 1003, 1006, 1005};
    info->modes = 0;
    for (size_t i = 0; i < sizeof(modes) / sizeof(*modes); ++i)
        if (mode(v, modes[i]))
            info->modes |= 1u << i;
    GhosttyTerminalScreen screen;
    TRY(ghostty_terminal_get(v->term, GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN, &screen));
    if (screen != GHOSTTY_TERMINAL_SCREEN_PRIMARY)
        info->modes |= 1u << 2;
    if (mode(v, 9))
        info->modes |= 1u << 5;
    if (!paint)
        return 0;
    GhosttyRenderStateColors colors = GHOSTTY_INIT_SIZED(GhosttyRenderStateColors);
    TRY(ghostty_render_state_get(v->render, GHOSTTY_RENDER_STATE_DATA_COLORS, &colors));
    GhosttyRenderStateRowIterator it = NULL;
    GhosttyRenderStateRowCells cells = NULL;
    TRY(ghostty_render_state_row_iterator_new(NULL, &it));
    GhosttyResult result = ghostty_render_state_row_cells_new(NULL, &cells);
    if (result != GHOSTTY_SUCCESS) {
        ghostty_render_state_row_iterator_free(it);
        return result;
    }
    result = ghostty_render_state_get(v->render, GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR, &it);
    bool reverse = mode(v, 5);
    GhosttyRenderStateDirty dirty = GHOSTTY_RENDER_STATE_DIRTY_FALSE;
    ghostty_render_state_get(v->render, GHOSTTY_RENDER_STATE_DATA_DIRTY, &dirty);
    uint16_t y = 0;
    while (result == GHOSTTY_SUCCESS && ghostty_render_state_row_iterator_next(it)) {
        bool row_dirty = false;
        result = ghostty_render_state_row_get(it, GHOSTTY_RENDER_STATE_ROW_DATA_DIRTY, &row_dirty);
        if (result != GHOSTTY_SUCCESS)
            break;
        if (!force && dirty != GHOSTTY_RENDER_STATE_DIRTY_FULL && !row_dirty) {
            ++y;
            continue;
        }
        result = ghostty_render_state_row_get(it, GHOSTTY_RENDER_STATE_ROW_DATA_CELLS, &cells);
        uint16_t x = 0;
        while (result == GHOSTTY_SUCCESS && ghostty_render_state_row_cells_next(cells)) {
            VgCell out = {0};
            GhosttyStyle style = GHOSTTY_INIT_SIZED(GhosttyStyle);
            result = ghostty_render_state_row_cells_get(
                cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_STYLE, &style);
            if (result != GHOSTTY_SUCCESS)
                break;
            GhosttyColorRgb fg = colors.foreground, bg = colors.background;
            ghostty_render_state_row_cells_get(
                cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_FG_COLOR, &fg);
            ghostty_render_state_row_cells_get(
                cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_BG_COLOR, &bg);
            if (style.bold && style.fg_color.tag == GHOSTTY_STYLE_COLOR_PALETTE &&
                style.fg_color.value.palette < 8)
                fg = colors.palette[style.fg_color.value.palette + 8];
            if (style.inverse != reverse) {
                GhosttyColorRgb tmp = fg;
                fg = bg;
                bg = tmp;
            }
            /* Fade toward the cell background, not black: darkening would make
             * faint text heavier than normal text on light palettes. */
            if (style.faint) {
                fg.r = (uint8_t)((fg.r * 66 + bg.r * 34) / 100);
                fg.g = (uint8_t)((fg.g * 66 + bg.g * 34) / 100);
                fg.b = (uint8_t)((fg.b * 66 + bg.b * 34) / 100);
            }
            GhosttyColorRgb ul = fg;
            if (style.underline_color.tag == GHOSTTY_STYLE_COLOR_RGB)
                ul = style.underline_color.value.rgb;
            if (style.underline_color.tag == GHOSTTY_STYLE_COLOR_PALETTE)
                ul = colors.palette[style.underline_color.value.palette];
            memcpy(out.foreground, &fg, 3);
            memcpy(out.background, &bg, 3);
            memcpy(out.underline_color, &ul, 3);
            out.bold = style.bold;
            out.italic = style.italic;
            out.underline = (uint8_t)style.underline;
            out.strikeout = style.strikethrough;
            out.hidden = style.invisible;
            bool selected = false;
            ghostty_render_state_row_cells_get(
                cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_SELECTED, &selected);
            out.selected = selected;
            GhosttyCell raw = 0;
            GhosttyCellWide wide = GHOSTTY_CELL_WIDE_NARROW;
            bool link = false;
            ghostty_render_state_row_cells_get(
                cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_RAW, &raw);
            ghostty_cell_get(raw, GHOSTTY_CELL_DATA_WIDE, &wide);
            ghostty_cell_get(raw, GHOSTTY_CELL_DATA_HAS_HYPERLINK, &link);
            out.wide_spacer =
                wide == GHOSTTY_CELL_WIDE_SPACER_HEAD || wide == GHOSTTY_CELL_WIDE_SPACER_TAIL;
            uint8_t stack[128];
            GhosttyBuffer text = {.ptr = stack, .cap = sizeof(stack)};
            result = ghostty_render_state_row_cells_get(
                cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_UTF8, &text);
            uint8_t *heap = NULL, *uri = NULL;
            size_t uri_len = 0;
            if (result == GHOSTTY_OUT_OF_SPACE) {
                heap = malloc(text.len);
                if (!heap) {
                    result = GHOSTTY_OUT_OF_MEMORY;
                    break;
                }
                text.ptr = heap;
                text.cap = text.len;
                result = ghostty_render_state_row_cells_get(
                    cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_UTF8, &text);
            }
            if (link) {
                GhosttyPoint point = {
                    .tag = GHOSTTY_POINT_TAG_VIEWPORT, .value = {.coordinate = {.x = x, .y = y}}};
                GhosttyGridRef ref = GHOSTTY_INIT_SIZED(GhosttyGridRef);
                if (ghostty_terminal_grid_ref(v->term, point, &ref) == GHOSTTY_SUCCESS &&
                    ghostty_grid_ref_hyperlink_uri(&ref, NULL, 0, &uri_len) ==
                        GHOSTTY_OUT_OF_SPACE) {
                    uri = malloc(uri_len);
                    if (uri) {
                        if (ghostty_grid_ref_hyperlink_uri(&ref, uri, uri_len, &uri_len) !=
                            GHOSTTY_SUCCESS)
                            uri_len = 0;
                    } else {
                        uri_len = 0;
                        result = GHOSTTY_OUT_OF_MEMORY;
                    }
                }
            }
            if (result == GHOSTTY_SUCCESS) {
                paint(userdata, x, y, &out, text.ptr, text.len, uri, uri_len);
                ++info->painted_cells;
            }
            free(uri);
            free(heap);
            ++x;
        }
        ++y;
    }
    ghostty_render_state_row_cells_free(cells);
    ghostty_render_state_row_iterator_free(it);
    if (result == GHOSTTY_SUCCESS)
        result = ghostty_render_state_clean(v->render);
    return result;
}

void vg_scroll(void *p, int64_t delta) {
    GhosttyTerminalScrollViewport viewport = {
        .tag = GHOSTTY_SCROLL_VIEWPORT_DELTA, .value = {.delta = delta}};
    ghostty_terminal_scroll_viewport(((VgTerminal *)p)->term, viewport);
}

int vg_clear_history(void *p) {
    VgTerminal *v = p;
    size_t zero = 0, limit = 64u * 1024u * 1024u;
    TRY(ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES, &zero));
    GhosttyResult result =
        ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES, &limit);
    if (result == GHOSTTY_SUCCESS)
        ++v->content_generation;
    return result;
}

int vg_select(void *p, int action, int kind, uint16_t x, uint16_t y, int right) {
    VgTerminal *v = p;
    if (action == 0) {
        ghostty_selection_gesture_reset(v->gesture, v->term);
        return ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_SELECTION, NULL);
    }
    if (action == 1) {
        ghostty_selection_gesture_reset(v->gesture, v->term);
        v->rectangle = kind == 1;
    }
    GhosttyPoint point = {
        .tag = GHOSTTY_POINT_TAG_VIEWPORT, .value = {.coordinate = {.x = x, .y = y}}};
    GhosttyGridRef ref = GHOSTTY_INIT_SIZED(GhosttyGridRef);
    TRY(ghostty_terminal_grid_ref(v->term, point, &ref));
    GhosttySelectionGestureEvent e = NULL;
    TRY(ghostty_selection_gesture_event_new(NULL, &e,
        action == 1 ? GHOSTTY_SELECTION_GESTURE_EVENT_TYPE_PRESS
                    : GHOSTTY_SELECTION_GESTURE_EVENT_TYPE_DRAG));
    GhosttySurfacePosition pos = {.x = x * 10 + (right ? 8 : 2), .y = y * 10 + 5};
    uint16_t cols = 0, rows = 0;
    ghostty_terminal_get(v->term, GHOSTTY_TERMINAL_DATA_COLS, &cols);
    ghostty_terminal_get(v->term, GHOSTTY_TERMINAL_DATA_ROWS, &rows);
    GhosttySelectionGestureGeometry geometry = {
        .columns = cols, .cell_width = 10, .screen_height = rows * 10};
    GhosttySelectionGestureBehaviors behaviors = {.single_click = kind == 2
            ? GHOSTTY_SELECTION_GESTURE_BEHAVIOR_WORD
            : kind == 3 ? GHOSTTY_SELECTION_GESTURE_BEHAVIOR_LINE
                        : GHOSTTY_SELECTION_GESTURE_BEHAVIOR_CELL};
    ghostty_selection_gesture_event_set(e, GHOSTTY_SELECTION_GESTURE_EVENT_OPT_REF, &ref);
    ghostty_selection_gesture_event_set(e, GHOSTTY_SELECTION_GESTURE_EVENT_OPT_POSITION, &pos);
    ghostty_selection_gesture_event_set(e, GHOSTTY_SELECTION_GESTURE_EVENT_OPT_GEOMETRY, &geometry);
    ghostty_selection_gesture_event_set(
        e, GHOSTTY_SELECTION_GESTURE_EVENT_OPT_RECTANGLE, &v->rectangle);
    ghostty_selection_gesture_event_set(
        e, GHOSTTY_SELECTION_GESTURE_EVENT_OPT_BEHAVIORS, &behaviors);
    GhosttySelection selection = GHOSTTY_INIT_SIZED(GhosttySelection);
    GhosttyResult result = ghostty_selection_gesture_event(v->gesture, v->term, e, &selection);
    ghostty_selection_gesture_event_free(e);
    if (result == GHOSTTY_SUCCESS)
        return ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_SELECTION, &selection);
    if (result == GHOSTTY_NO_VALUE)
        return action == 1 ? ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_SELECTION, NULL)
                           : 0;
    return result;
}

static size_t search_advance(size_t index, size_t total, int previous) {
    return previous ? (index + 1 == total ? 0 : index + 1) : (index == 0 ? total - 1 : index - 1);
}

static bool search_scroll_target(VgTerminal *v, const GhosttySelection *selection, size_t *target) {
    GhosttyPointCoordinate point = {0};
    GhosttyTerminalScrollbar bar = {0};
    if (ghostty_terminal_point_from_grid_ref(
            v->term, &selection->start, GHOSTTY_POINT_TAG_SCREEN, &point) != GHOSTTY_SUCCESS ||
        ghostty_terminal_get(v->term, GHOSTTY_TERMINAL_DATA_SCROLLBAR, &bar) != GHOSTTY_SUCCESS)
        return false;
    size_t row = bar.offset;
    if (point.y < bar.offset)
        row = point.y;
    else if ((uint64_t)point.y >= bar.offset + bar.len)
        row = point.y - bar.len + 1;
    *target = row;
    return row != bar.offset;
}

static int search_begin(
    VgTerminal *v, const uint8_t *needle_bytes, size_t needle_len, int previous) {
    GhosttyString current = {0};
    GhosttyResult have_needle = ghostty_search_get(v->search, GHOSTTY_SEARCH_DATA_NEEDLE, &current);
    if (have_needle != GHOSTTY_SUCCESS && have_needle != GHOSTTY_NO_VALUE)
        return have_needle;
    bool new_needle = have_needle != GHOSTTY_SUCCESS || current.len != needle_len ||
        memcmp(current.ptr, needle_bytes, needle_len) != 0;
    bool new_content = v->search_generation != v->content_generation;
    if (new_needle) {
        // Ghostty's needle comparison ignores ASCII case. Clear first so
        // a case-only change really restarts the literal search.
        TRY(ghostty_search_set(v->search, GHOSTTY_SEARCH_OPT_NEEDLE, NULL));
        GhosttyString needle = {needle_bytes, needle_len};
        TRY(ghostty_search_set(v->search, GHOSTTY_SEARCH_OPT_NEEDLE, &needle));
    }
    if (new_needle || new_content) {
        free(v->search_matches);
        v->search_matches = NULL;
        v->search_index_ready = false;
        v->search_last_valid = false;
        TRY(ghostty_search_feed(v->search));
    }
    v->search_scanned = 0;
    v->search_generation = v->content_generation;
    v->search_pending = true;
    if (v->search_index_ready && v->search_total)
        v->search_cursor = v->search_last_valid
            ? search_advance(v->search_last, v->search_total, previous)
            : (previous ? 0 : v->search_total - 1);
    return GHOSTTY_SUCCESS;
}

// 1 = index ready, 2 = another bounded feed/tick is needed, 0 = no matches.
static int search_load_index(VgTerminal *v, int previous) {
    if (v->search_index_ready)
        return 1;
    GhosttySearchStatus status;
    TRY(ghostty_search_get(v->search, GHOSTTY_SEARCH_DATA_STATUS, &status));
    if (status == GHOSTTY_SEARCH_STATUS_FEED_REQUIRED) {
        TRY(ghostty_search_feed(v->search));
        return 2;
    }
    if (status == GHOSTTY_SEARCH_STATUS_RUNNING) {
        TRY(ghostty_search_tick(v->search, &status));
        return 2;
    }
    TRY(ghostty_search_get(v->search, GHOSTTY_SEARCH_DATA_TOTAL_MATCHES, &v->search_total));
    if (!v->search_total) {
        v->search_pending = false;
        return 0;
    }
    // Keep the index bounded even for pathological one-character output.
    // Above this cap, inspect one match per slice through Ghostty's cursor.
    if (v->search_total <= 16u * 1024u * 1024u / sizeof(GhosttySelection)) {
        GhosttySelectionBuffer matches = {0};
        v->search_matches = malloc(v->search_total * sizeof(GhosttySelection));
        if (!v->search_matches) {
            v->search_pending = false;
            return GHOSTTY_OUT_OF_MEMORY;
        }
        matches.ptr = v->search_matches;
        matches.cap = v->search_total;
        GhosttyResult fetched =
            ghostty_search_get(v->search, GHOSTTY_SEARCH_DATA_MATCHES, &matches);
        if (fetched != GHOSTTY_SUCCESS) {
            free(v->search_matches);
            v->search_matches = NULL;
            v->search_pending = false;
            return fetched;
        }
        v->search_total = matches.len;
    }
    v->search_index_ready = true;
    v->search_cursor = previous ? 0 : v->search_total - 1;
    return 1;
}

int vg_search_step(void *p, const uint8_t *s, size_t n, int previous, int continuation) {
    VgTerminal *v = p;
    if (!n) {
        v->search_pending = false;
        v->search_last_valid = false;
        v->search_index_ready = false;
        free(v->search_matches);
        v->search_matches = NULL;
        TRY(ghostty_search_set(v->search, GHOSTTY_SEARCH_OPT_NEEDLE, NULL));
        GhosttySearchScroll normal_scroll = GHOSTTY_SEARCH_SCROLL_IF_NEEDED;
        TRY(ghostty_search_set(v->search, GHOSTTY_SEARCH_OPT_SELECT_SCROLL, &normal_scroll));
        TRY(vg_select(p, 0, 0, 0, 0, 0));
        return 0;
    }
    if (!continuation || !v->search_pending || v->search_generation != v->content_generation) {
        int started = search_begin(v, s, n, previous);
        if (started != GHOSTTY_SUCCESS)
            return started;
    }
    int index_state = search_load_index(v, previous);
    if (index_state != 1)
        return index_state;
    if (v->search_scanned >= v->search_total) {
        v->search_pending = false;
        return 0;
    }
    uint8_t *text = malloc(n);
    if (!text) {
        v->search_pending = false;
        return GHOSTTY_OUT_OF_MEMORY;
    }
    int result = 2;
    const size_t budget = v->search_matches ? 64 : 1;
    for (size_t step = 0; step < budget && v->search_scanned < v->search_total; ++step) {
        GhosttySelection selected = GHOSTTY_INIT_SIZED(GhosttySelection);
        GhosttyResult status = GHOSTTY_SUCCESS;
        if (v->search_matches)
            selected = v->search_matches[v->search_cursor];
        else {
            GhosttySearchScroll no_scroll = GHOSTTY_SEARCH_SCROLL_NONE;
            status = ghostty_search_set(v->search, GHOSTTY_SEARCH_OPT_SELECT_SCROLL, &no_scroll);
            if (status == GHOSTTY_SUCCESS)
                status = ghostty_search_set(v->search,
                    previous ? GHOSTTY_SEARCH_OPT_SELECT_NEXT : GHOSTTY_SEARCH_OPT_SELECT_PREV,
                    NULL);
            if (status == GHOSTTY_SUCCESS)
                status =
                    ghostty_search_get(v->search, GHOSTTY_SEARCH_DATA_SELECTED_MATCH, &selected);
        }
        if (status != GHOSTTY_SUCCESS) {
            result = status;
            break;
        }
        GhosttyTerminalSelectionFormatOptions options =
            GHOSTTY_INIT_SIZED(GhosttyTerminalSelectionFormatOptions);
        options.unwrap = true;
        options.selection = &selected;
        size_t len = 0;
        status = ghostty_terminal_selection_format_buf(v->term, options, text, n, &len);
        ++v->search_scanned;
        if (status == GHOSTTY_OUT_OF_SPACE ||
            (status == GHOSTTY_SUCCESS && (len != n || memcmp(text, s, n) != 0))) {
            v->search_cursor = search_advance(v->search_cursor, v->search_total, previous);
            continue;
        }
        if (status != GHOSTTY_SUCCESS) {
            result = status;
            break;
        }
        size_t target = 0;
        bool should_scroll = search_scroll_target(v, &selected, &target);
        status = ghostty_terminal_set(v->term, GHOSTTY_TERMINAL_OPT_SELECTION, &selected);
        if (status != GHOSTTY_SUCCESS) {
            result = status;
            break;
        }
        if (should_scroll)
            ghostty_terminal_scroll_viewport(v->term,
                (GhosttyTerminalScrollViewport){
                    .tag = GHOSTTY_SCROLL_VIEWPORT_ROW, .value = {.row = target}});
        v->search_last = v->search_cursor;
        v->search_last_valid = true;
        result = 1;
        break;
    }
    free(text);
    if (v->search_scanned >= v->search_total && result == 2)
        result = 0;
    if (result != 2) {
        v->search_pending = false;
        GhosttySearchScroll normal_scroll = GHOSTTY_SEARCH_SCROLL_IF_NEEDED;
        ghostty_search_set(v->search, GHOSTTY_SEARCH_OPT_SELECT_SCROLL, &normal_scroll);
    }
    return result;
}

int vg_search(void *p, const uint8_t *s, size_t n, int previous) {
    int result = vg_search_step(p, s, n, previous, 0);
    while (result == 2)
        result = vg_search_step(p, s, n, previous, 1);
    return result;
}

int vg_text(void *p, uint8_t **out, size_t *len, int selection) {
    VgTerminal *v = p;
    *out = NULL;
    *len = 0;
    GhosttyResult r;
    if (selection) {
        GhosttyTerminalSelectionFormatOptions options =
            GHOSTTY_INIT_SIZED(GhosttyTerminalSelectionFormatOptions);
        options.trim = true;
        options.unwrap = true;
        r = ghostty_terminal_selection_format_alloc(v->term, NULL, options, out, len);
    } else {
        GhosttyFormatterTerminalOptions options =
            GHOSTTY_INIT_SIZED(GhosttyFormatterTerminalOptions);
        options.emit = GHOSTTY_FORMATTER_FORMAT_PLAIN;
        options.trim = true;
        GhosttyFormatter f = NULL;
        TRY(ghostty_formatter_terminal_new(NULL, &f, v->term, options));
        r = ghostty_formatter_format_alloc(f, NULL, out, len);
        ghostty_formatter_free(f);
    }
    if (r != GHOSTTY_SUCCESS) {
        *out = NULL;
        *len = 0;
    }
    return (int)r;
}

void vg_buffer_free(uint8_t *p, size_t n) {
    ghostty_free(NULL, p, n);
}

int vg_recent_text(void *p, uint8_t **out, size_t *len, size_t lines) {
    VgTerminal *v = p;
    size_t total = 0;
    uint16_t cols = 0;
    *out = NULL;
    *len = 0;
    TRY(ghostty_terminal_get(v->term, GHOSTTY_TERMINAL_DATA_TOTAL_ROWS, &total));
    TRY(ghostty_terminal_get(v->term, GHOSTTY_TERMINAL_DATA_COLS, &cols));
    if (!total || !cols)
        return GHOSTTY_NO_VALUE;
    GhosttySelection selection = GHOSTTY_INIT_SIZED(GhosttySelection);
    GhosttyPoint first = {.tag = GHOSTTY_POINT_TAG_SCREEN,
        .value = {.coordinate = {.x = 0, .y = (uint32_t)(total > lines ? total - lines : 0)}}};
    GhosttyPoint last = {.tag = GHOSTTY_POINT_TAG_SCREEN,
        .value = {.coordinate = {.x = cols - 1, .y = (uint32_t)(total - 1)}}};
    TRY(ghostty_terminal_grid_ref(v->term, first, &selection.start));
    TRY(ghostty_terminal_grid_ref(v->term, last, &selection.end));
    GhosttyTerminalSelectionFormatOptions options =
        GHOSTTY_INIT_SIZED(GhosttyTerminalSelectionFormatOptions);
    options.trim = true;
    options.selection = &selection;
    GhosttyResult r = ghostty_terminal_selection_format_alloc(v->term, NULL, options, out, len);
    if (r != GHOSTTY_SUCCESS) {
        *out = NULL;
        *len = 0;
    }
    return (int)r;
}
