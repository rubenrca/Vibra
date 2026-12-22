#ifndef VIBRA_WINDOW_BRIDGE_H
#define VIBRA_WINDOW_BRIDGE_H

#include <stdbool.h>

// Starts a native macOS window drag from the mouse-down event currently being
// dispatched. This lets Vibra keep interactive controls out of the drag region.
void vibra_start_window_drag(void);
void vibra_restore_window_frame(void *view);
void vibra_position_torn_window(void *view);

#endif
