// SPDX-License-Identifier: MIT
#ifndef ARMR_DESKTOP_WINDOW_H
#define ARMR_DESKTOP_WINDOW_H
#include <stdint.h>
typedef struct armr_host_window armr_host_window;
typedef struct { uint32_t abi,kind; uintptr_t display,render_window,visible_window; uint32_t visual; } armr_window_handles;
typedef struct { uint32_t kind; int32_t x,y; } armr_window_event;
enum { ARMR_WIN_CLOSE=1,ARMR_WIN_RESIZE,ARMR_WIN_REDRAW,ARMR_WIN_FOCUS,ARMR_WIN_DOWN,ARMR_WIN_UP,ARMR_WIN_MOVE,ARMR_WIN_ESCAPE,ARMR_WIN_MAPPED,ARMR_WIN_CANCEL,ARMR_WIN_KEY_DOWN,ARMR_WIN_KEY_UP,ARMR_WIN_LOST };
armr_host_window *armr_win_open(uint32_t width,uint32_t height,armr_window_handles *out);
// 1: event; 0: timeout/no translatable event; negative: explicit host failure.
int armr_win_poll(armr_host_window *window,uint32_t timeout_ms,armr_window_event *out);
void armr_win_close(armr_host_window *window);
#endif
