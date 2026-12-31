#pragma once

// Linux game window: an SDL2 window plus the native handles EGL needs to
// render into it. Kept in its own translation unit so the X11 headers that
// SDL_syswm.h pulls in never reach the runtime's other sources.

#include <cstdint>
#include <string>

namespace isomr::host_window {

struct NativeWindow {
    void* sdl_window = nullptr;        // SDL_Window*
    std::int32_t egl_platform = 0;     // X11, Wayland or explicit surfaceless EGL
    void* egl_native_display = nullptr;
    std::uintptr_t egl_native_window = 0;
    bool offscreen = false;             // No physical window; real EGL pbuffer.
    void* wayland_egl_window = nullptr;  // owned when on Wayland
};

// Optional in-process diagnostic on the creating thread, consumed once after
// a window is successfully ready. Never observes another process or a guest.
using CreatedObserver=void(*)(std::uint32_t);
void ObserveNextCreated(CreatedObserver observer);

// Starts the SDL video subsystem (reference-counted by SDL), creates a hidden
// window of `width` x `height` and fills `out`. Uses X11 unless
// SDL_VIDEODRIVER asks for something else; Wayland sessions run it through
// XWayland by default. An explicit SDL_VIDEODRIVER=offscreen selects a
// logical SDL window and a real surfaceless EGL pbuffer (no display).
bool Create(const char* title, int width, int height, NativeWindow* out,
            std::string* error);
// Destroys what Create made and releases its SDL video reference.
void Destroy(NativeWindow* window);

}  // namespace isomr::host_window
