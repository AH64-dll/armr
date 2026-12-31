// POSIX (Linux) helpers for native_gles.cpp, included inside its anonymous
// namespace in place of the Win32 window procedure, GDI blit and BMP writer.
// The window is an SDL2 window; EGL renders straight into it, so Linux needs
// no CPU readback to show a frame. See docs/migration/LINUX-PORT.md (P4, P5).

SDL_Window* SdlWindow(HWND__* window) {
    return reinterpret_cast<SDL_Window*>(window);
}

// The capture variables are ASCII names passed as wide literals so both
// hosts share the call sites.
std::string AsciiName(const wchar_t* wide) {
    std::string name;
    for (; wide != nullptr && *wide != L'\0'; ++wide)
        name.push_back(static_cast<char>(*wide & 0x7F));
    return name;
}

void PutLe16(std::uint8_t* out, std::uint32_t value) {
    out[0] = static_cast<std::uint8_t>(value);
    out[1] = static_cast<std::uint8_t>(value >> 8U);
}

void PutLe32(std::uint8_t* out, std::uint32_t value) {
    for (unsigned i = 0; i < 4; ++i)
        out[i] = static_cast<std::uint8_t>(value >> (8U * i));
}

// Same 24-bit bottom-up BMP the Windows writer produces.
bool WriteFrameBmp(const std::string& path, const char* capture_source,
                   const std::vector<std::uint8_t>& rgba, std::size_t width,
                   std::size_t height, std::string* error) {
    constexpr std::size_t kRgbChannels = 3;
    constexpr std::size_t kHeaderBytes = 14 + 40;
    const std::size_t row_bytes =
        (width * kRgbChannels + 3U) & ~std::size_t{3};
    const std::size_t pixel_bytes = row_bytes * height;
    if (width > 0x7FFFFFFFU || height > 0x7FFFFFFFU ||
        pixel_bytes > 0xFFFFFFFFULL - kHeaderBytes) {
        SetError(error, "native GLES draw capture is out of BMP range");
        return false;
    }
    std::uint8_t header[kHeaderBytes]{};
    header[0] = 'B';
    header[1] = 'M';
    PutLe32(header + 2,
            static_cast<std::uint32_t>(kHeaderBytes + pixel_bytes));
    PutLe32(header + 10, static_cast<std::uint32_t>(kHeaderBytes));
    PutLe32(header + 14, 40);
    PutLe32(header + 18, static_cast<std::uint32_t>(width));
    PutLe32(header + 22, static_cast<std::uint32_t>(height));
    PutLe16(header + 26, 1);
    PutLe16(header + 28, 24);
    PutLe32(header + 34, static_cast<std::uint32_t>(pixel_bytes));
    FILE* file = std::fopen(path.c_str(), "wb");
    if (file == nullptr) {
        SetError(error, "native GLES could not open the draw-capture file");
        return false;
    }
    bool ok = std::fwrite(header, sizeof(header), 1, file) == 1;
    std::vector<std::uint8_t> row(row_bytes, 0);
    for (std::size_t y = 0; ok && y < height; ++y) {
        const std::size_t source_row = y * width * 4U;
        for (std::size_t x = 0; x < width; ++x) {
            const std::size_t source = source_row + x * 4U;
            const std::size_t destination = x * kRgbChannels;
            row[destination] = rgba[source + 2U];
            row[destination + 1U] = rgba[source + 1U];
            row[destination + 2U] = rgba[source];
        }
        ok = std::fwrite(row.data(), 1, row.size(), file) == row.size();
    }
    ok = std::fclose(file) == 0 && ok;
    if (!ok) {
        SetError(error, "native GLES could not write the draw-capture file");
        return false;
    }
    std::printf("ISOMR_FRAME_CAPTURE source=%s format=bmp width=%zu "
                "height=%zu path=%s\n",
                capture_source, width, height, path.c_str());
    return true;
}

bool CaptureRequestedFrame(const wchar_t* capture_variable,
                           const char* capture_source,
                           const std::vector<std::uint8_t>& rgba,
                           std::size_t width, std::size_t height,
                           std::string* error) {
    const std::string path = host::Env(AsciiName(capture_variable).c_str());
    if (path.empty()) return true;
    return WriteFrameBmp(path, capture_source, rgba, width, height, error);
}

bool DrawCaptureRequested(bool* requested, std::string*) {
    if (requested == nullptr) return false;
    const char* path = std::getenv("ISOMR_DRAW_CAPTURE_BMP");
    *requested = path != nullptr && *path != '\0';
    return true;
}

bool RequestedPresentCapture(std::size_t* present,
                             bool* requested,
                             std::string* error) {
    if (present == nullptr || requested == nullptr) return false;
    *present = 0;
    *requested = false;
    const std::string text = host::Env("ISOMR_PRESENT_CAPTURE_INDEX");
    if (text.empty()) return true;
    char* end = nullptr;
    errno = 0;
    const unsigned long long value = std::strtoull(text.c_str(), &end, 10);
    if (errno != 0 || end == text.c_str() || end == nullptr ||
        *end != '\0' || value == 0 ||
        value > (std::numeric_limits<std::size_t>::max)()) {
        SetError(error, "native GLES present-capture index is invalid");
        return false;
    }
    *present = static_cast<std::size_t>(value);
    *requested = true;
    return true;
}

std::size_t RequestedPresentCaptureEvery() {
    static const std::size_t every = [] {
        const std::int64_t value =
            host::EnvInt("ISOMR_PRESENT_CAPTURE_EVERY", 0);
        return value > 0 ? static_cast<std::size_t>(value) : std::size_t{0};
    }();
    return every;
}

// Win32 virtual-key codes, which is what the key path downstream expects
// from either host.
std::uint32_t VirtualKeyFromSdl(SDL_Keycode key) {
    if (key >= SDLK_a && key <= SDLK_z)
        return static_cast<std::uint32_t>('A' + (key - SDLK_a));
    if (key >= SDLK_0 && key <= SDLK_9)
        return static_cast<std::uint32_t>('0' + (key - SDLK_0));
    if (key >= SDLK_F1 && key <= SDLK_F12)
        return static_cast<std::uint32_t>(0x70 + (key - SDLK_F1));
    switch (key) {
    case SDLK_BACKSPACE: return 0x08;
    case SDLK_TAB: return 0x09;
    case SDLK_RETURN:
    case SDLK_KP_ENTER: return 0x0D;
    case SDLK_LSHIFT:
    case SDLK_RSHIFT: return 0x10;
    case SDLK_LCTRL:
    case SDLK_RCTRL: return 0x11;
    case SDLK_LALT:
    case SDLK_RALT: return 0x12;
    case SDLK_PAUSE: return 0x13;
    case SDLK_ESCAPE: return 0x1B;
    case SDLK_SPACE: return 0x20;
    case SDLK_PAGEUP: return 0x21;
    case SDLK_PAGEDOWN: return 0x22;
    case SDLK_END: return 0x23;
    case SDLK_HOME: return 0x24;
    case SDLK_LEFT: return 0x25;
    case SDLK_UP: return 0x26;
    case SDLK_RIGHT: return 0x27;
    case SDLK_DOWN: return 0x28;
    case SDLK_INSERT: return 0x2D;
    case SDLK_DELETE: return 0x2E;
    default: return 0;
    }
}

// Committed text arrives as UTF-8; the guest's text path takes UTF-16 code
// units, like WM_CHAR.
void AppendTextEvents(NativeWindowState* state, const char* text) {
    const std::wstring wide = host::PathFromUtf8(text);
    for (const wchar_t character : wide) {
        auto code = static_cast<std::uint32_t>(character);
        if (code >= 0x10000) {
            code -= 0x10000;
            (void)AppendKeyEvent(state, NativeKeyAction::kChar,
                                 0xD800 + (code >> 10U));
            (void)AppendKeyEvent(state, NativeKeyAction::kChar,
                                 0xDC00 + (code & 0x3FFU));
        } else {
            (void)AppendKeyEvent(state, NativeKeyAction::kChar, code);
        }
    }
}

bool AppendSdlPointerEvent(SDL_Window* window, NativeWindowState* state,
                           NativePointerAction action, std::int32_t x,
                           std::int32_t y) {
    int width = 0;
    int height = 0;
    SDL_GetWindowSize(window, &width, &height);
    if (width <= 0 || height <= 0) {
        RecordWindowInputError(
            state, "native GLES could not read pointer client dimensions");
        return false;
    }
    state->last_x = x;
    state->last_y = y;
    state->last_client_width = width;
    state->last_client_height = height;
    return AppendPointerEvent(state, action, x, y, width, height);
}

void CancelActivePointer(NativeWindowState* state) {
    if (state == nullptr || !state->pointer_active) return;
    state->pointer_active = false;
    (void)AppendPointerEvent(state, NativePointerAction::kCancel,
                             state->last_x, state->last_y,
                             state->last_client_width,
                             state->last_client_height);
    (void)SDL_CaptureMouse(SDL_FALSE);
}

// Mirrors NativeGlesWindowProcedure: left button down/move/up become pointer
// events, focus loss cancels, close hides the window and sets the flag.
void HandleSdlEvent(SDL_Window* window, NativeWindowState* state,
                    const SDL_Event& event) {
    const Uint32 window_id = SDL_GetWindowID(window);
    switch (event.type) {
    case SDL_FINGERDOWN: case SDL_FINGERUP: case SDL_FINGERMOTION: {
        const auto& f=event.tfinger;
        if(!AcceptWindowInput(state)||f.windowID!=window_id||f.touchId==SDL_MOUSE_TOUCHID)return;
        const auto action=event.type==SDL_FINGERDOWN?NativePointerAction::kDown:
                          event.type==SDL_FINGERUP?NativePointerAction::kUp:NativePointerAction::kMove;
        AppendTouchContact(state,action,f.touchId,f.fingerId,f.x,f.y,f.pressure,false,
                           ContactSampleAgeMs(SDL_GetTicks(),f.timestamp));
        return;
    }
    case SDL_MOUSEBUTTONDOWN:
        if(state->state_events_enabled && event.button.which==SDL_TOUCH_MOUSEID)return;
        if (event.button.windowID != window_id ||
            event.button.button != SDL_BUTTON_LEFT || state->pointer_active ||
            !AcceptWindowInput(state))
            return;
        (void)SDL_CaptureMouse(SDL_TRUE);
        state->pointer_active = true;
        if (!AppendSdlPointerEvent(window, state, NativePointerAction::kDown,
                                   event.button.x, event.button.y))
            CancelActivePointer(state);
        return;
    case SDL_MOUSEMOTION:
        if(state->state_events_enabled && event.motion.which==SDL_TOUCH_MOUSEID)return;
        if (event.motion.windowID == window_id && state->pointer_active)
            (void)AppendSdlPointerEvent(window, state,
                                        NativePointerAction::kMove,
                                        event.motion.x, event.motion.y);
        return;
    case SDL_MOUSEBUTTONUP:
        if(state->state_events_enabled && event.button.which==SDL_TOUCH_MOUSEID)return;
        if (event.button.windowID != window_id ||
            event.button.button != SDL_BUTTON_LEFT || !state->pointer_active)
            return;
        (void)AppendSdlPointerEvent(window, state, NativePointerAction::kUp,
                                    event.button.x, event.button.y);
        state->pointer_active = false;
        (void)SDL_CaptureMouse(SDL_FALSE);
        return;
    case SDL_TEXTINPUT:
        if (event.text.windowID == window_id)
            AppendTextEvents(state, event.text.text);
        return;
    case SDL_KEYDOWN:
    case SDL_KEYUP: {
        if (event.key.windowID != window_id) return;
        const std::uint32_t virtual_key =
            VirtualKeyFromSdl(event.key.keysym.sym);
        if (virtual_key == 0) return;
        (void)AppendKeyEvent(state,
                             event.type == SDL_KEYDOWN
                                 ? NativeKeyAction::kKeyDown
                                 : NativeKeyAction::kKeyUp,
                             virtual_key, event.type == SDL_KEYDOWN && event.key.repeat != 0);
        return;
    }
    case SDL_WINDOWEVENT:
        if (event.window.windowID != window_id) return;
        if (event.window.event == SDL_WINDOWEVENT_FOCUS_LOST) {
            AppendTouchContact(state,NativePointerAction::kCancel);
            CancelActivePointer(state);
            AppendWindowStateEvent(state, NativeWindowStateAction::kFocusLost);
        } else if (event.window.event == SDL_WINDOWEVENT_FOCUS_GAINED) {
            AppendWindowStateEvent(state, NativeWindowStateAction::kFocusGained);
        } else if (event.window.event == SDL_WINDOWEVENT_MINIMIZED) {
            AppendTouchContact(state,NativePointerAction::kCancel);
            CancelActivePointer(state);
            AppendWindowStateEvent(state, NativeWindowStateAction::kMinimized);
        } else if (event.window.event == SDL_WINDOWEVENT_RESTORED) {
            AppendWindowStateEvent(state, NativeWindowStateAction::kRestored);
        } else if (event.window.event == SDL_WINDOWEVENT_CLOSE) {
            AppendTouchContact(state,NativePointerAction::kCancel);
            CancelActivePointer(state);
            state->close_requested = true;
            SDL_HideWindow(window);
        }
        return;
    case SDL_QUIT:
        AppendTouchContact(state,NativePointerAction::kCancel);
        CancelActivePointer(state);
        state->close_requested = true;
        return;
    default:
        return;
    }
}
