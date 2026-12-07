#ifndef VIBRA_WINDOW_BRIDGE_H
#define VIBRA_WINDOW_BRIDGE_H

#include <stdbool.h>

// Starts a native macOS window drag from the mouse-down event currently being
// dispatched. This lets Vibra keep interactive controls out of the drag region.
void vibra_start_window_drag(void);
void vibra_restore_window_frame(void *view);

// Whether this macOS draws Liquid Glass (NSGlassEffectView, macOS 26 and later).
bool vibra_native_glass_available(void);
// Puts a Liquid Glass backdrop under the GPUI view of `view`'s window, tinted
// toward the given sRGB color, or removes it when `enabled` is false.
void vibra_set_window_glass(void *view, bool enabled, double red, double green, double blue,
                            double alpha, double corner_radius);

#endif
