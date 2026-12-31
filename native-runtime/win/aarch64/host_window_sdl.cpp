#include "host_window.h"

#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <SDL2/SDL.h>
#include <SDL2/SDL_syswm.h>

#include <cstdlib>
#include <cstring>
#include <dlfcn.h>

namespace isomr::host_window {
namespace {

thread_local CreatedObserver next_created=nullptr;
void NotifyCreated(SDL_Window* window){auto observer=next_created;next_created=nullptr;if(observer)observer(SDL_GetWindowID(window));}

void SetError(std::string* error, std::string message) {
    if (error != nullptr) *error = std::move(message);
}

// libwayland-egl is loaded only when SDL picked Wayland, so X11-only systems
// need no Wayland libraries.
struct WaylandEgl {
    void* library = nullptr;
    void* (*create)(void* surface, int width, int height) = nullptr;
    void (*destroy)(void* window) = nullptr;
};

bool LoadWaylandEgl(WaylandEgl* out) {
    static WaylandEgl loaded = [] {
        WaylandEgl result;
        result.library = dlopen("libwayland-egl.so.1", RTLD_NOW | RTLD_LOCAL);
        if (result.library != nullptr) {
            result.create = reinterpret_cast<void* (*)(void*, int, int)>(
                dlsym(result.library, "wl_egl_window_create"));
            result.destroy = reinterpret_cast<void (*)(void*)>(
                dlsym(result.library, "wl_egl_window_destroy"));
        }
        return result;
    }();
    *out = loaded;
    return loaded.create != nullptr && loaded.destroy != nullptr;
}

}  // namespace

void ObserveNextCreated(CreatedObserver observer){next_created=observer;}

bool Create(const char* title, int width, int height, NativeWindow* out,
            std::string* error) {
    if (out == nullptr || width <= 0 || height <= 0) {
        SetError(error, "game window arguments are invalid");
        return false;
    }
    *out = {};
    const char* requested_driver = std::getenv("SDL_VIDEODRIVER");
    const bool requested_offscreen =
        requested_driver != nullptr && std::strcmp(requested_driver, "offscreen") == 0;
    if (requested_driver == nullptr || *requested_driver == '\0')
        SDL_SetHint(SDL_HINT_VIDEODRIVER, "x11");
    if (SDL_InitSubSystem(SDL_INIT_VIDEO | SDL_INIT_EVENTS) != 0) {
        SetError(error, std::string("SDL could not start video: ") +
                            SDL_GetError());
        return false;
    }
    SDL_Window* window = SDL_CreateWindow(
        title, SDL_WINDOWPOS_CENTERED, SDL_WINDOWPOS_CENTERED, width, height,
        SDL_WINDOW_HIDDEN);
    if (window == nullptr) {
        SetError(error, std::string("SDL could not create the game window: ") +
                            SDL_GetError());
        SDL_QuitSubSystem(SDL_INIT_VIDEO | SDL_INIT_EVENTS);
        return false;
    }
    // SDL's offscreen driver has no native window-manager handles. Only an
    // explicit caller request opts in; never replace a failed desktop with
    // offscreen success. SDL still supplies the logical event/window state.
    if (requested_offscreen) {
        const char* driver = SDL_GetCurrentVideoDriver();
        if (driver == nullptr || std::strcmp(driver, "offscreen") != 0) {
            SetError(error, "requested the SDL offscreen driver but it is not active");
            SDL_DestroyWindow(window);
            SDL_QuitSubSystem(SDL_INIT_VIDEO | SDL_INIT_EVENTS);
            return false;
        }
        out->sdl_window = window;
        out->egl_platform = EGL_PLATFORM_SURFACELESS_MESA;
        out->offscreen = true;
        NotifyCreated(window);return true;
    }
    SDL_SysWMinfo info;
    SDL_VERSION(&info.version);
    if (SDL_GetWindowWMInfo(window, &info) != SDL_TRUE) {
        SetError(error, std::string("SDL could not describe the game window: ") +
                            SDL_GetError());
        SDL_DestroyWindow(window);
        SDL_QuitSubSystem(SDL_INIT_VIDEO | SDL_INIT_EVENTS);
        return false;
    }
    out->sdl_window = window;
    switch (info.subsystem) {
#if defined(SDL_VIDEO_DRIVER_X11)
    case SDL_SYSWM_X11:
        out->egl_platform = EGL_PLATFORM_X11_KHR;
        out->egl_native_display = info.info.x11.display;
        out->egl_native_window =
            static_cast<std::uintptr_t>(info.info.x11.window);
        NotifyCreated(window);return true;
#endif
#if defined(SDL_VIDEO_DRIVER_WAYLAND)
    case SDL_SYSWM_WAYLAND: {
        WaylandEgl wayland;
        if (!LoadWaylandEgl(&wayland)) {
            SetError(error, "libwayland-egl.so.1 is missing; install it or "
                            "run with SDL_VIDEODRIVER=x11");
            break;
        }
        out->wayland_egl_window =
            wayland.create(info.info.wl.surface, width, height);
        if (out->wayland_egl_window == nullptr) {
            SetError(error, "could not create the Wayland EGL window");
            break;
        }
        out->egl_platform = EGL_PLATFORM_WAYLAND_KHR;
        out->egl_native_display = info.info.wl.display;
        out->egl_native_window =
            reinterpret_cast<std::uintptr_t>(out->wayland_egl_window);
        NotifyCreated(window);return true;
    }
#endif
    default:
        SetError(error, "the SDL video driver has no EGL window support here");
        break;
    }
    Destroy(out);
    return false;
}

void Destroy(NativeWindow* window) {
    if (window == nullptr || window->sdl_window == nullptr) return;
    if (window->wayland_egl_window != nullptr) {
        WaylandEgl wayland;
        if (LoadWaylandEgl(&wayland)) wayland.destroy(window->wayland_egl_window);
    }
    SDL_DestroyWindow(static_cast<SDL_Window*>(window->sdl_window));
    SDL_QuitSubSystem(SDL_INIT_VIDEO | SDL_INIT_EVENTS);
    *window = {};
}

}  // namespace isomr::host_window
