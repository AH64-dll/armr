#include "armr_gfx_raster.h"
#ifdef _WIN32
#define NOMINMAX
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#endif

#include <EGL/egl.h>
#include <EGL/eglext.h>
#ifdef _WIN32
#include <EGL/eglext_angle.h>
#endif
#include <GLES2/gl2.h>
#ifndef APIENTRY
// windows.h defines APIENTRY; elsewhere the Khronos header's GL_APIENTRY is
// the same calling convention.
#define APIENTRY GL_APIENTRY
#endif
// GL_EXT_read_format_bgra; the GLES2 headers may not declare it but ANGLE's
// D3D11 backend stores the backbuffer natively as BGRA so this is the
// zero-conversion readback format for the GDI present path.
#ifndef GL_BGRA_EXT
#define GL_BGRA_EXT 0x80E1
#endif
// GLES3 vertex-array objects are exported by the ANGLE libGLESv2 we
// link, but the GLES2 headers do not declare them; cocos2d loads these
// entry points through eglGetProcAddress at runtime.
extern "C" {
void APIENTRY glGenVertexArrays(GLsizei count, GLuint* arrays);
void APIENTRY glBindVertexArray(GLuint array);
void APIENTRY glDeleteVertexArrays(GLsizei count, GLuint* arrays);
// GLES3 indexed-string query exported by the ANGLE libGLESv2 we link; the
// GLES2 headers do not declare it. Unity resolves it through dlsym and calls
// it to enumerate extensions when it detects an ES3-capable function surface.
const GLubyte* APIENTRY glGetStringi(GLenum name, GLuint index);
// GLES3 immutable texture storage, exported by the ANGLE libGLESv2 we link
// (GL_EXT_texture_storage is advertised). The GLES2 headers do not declare
// these; Unity's GLES3 device allocates render-target storage through them.
void APIENTRY glTexStorage2D(GLenum target, GLsizei levels,
                             GLenum internalformat, GLsizei width,
                             GLsizei height);
void APIENTRY glTexStorage3D(GLenum target, GLsizei levels,
                             GLenum internalformat, GLsizei width,
                             GLsizei height, GLsizei depth);
// GLES3 surface resolved by Unity's GfxDeviceGLES3 through
// dlsym/eglGetProcAddress: buffer mapping/copy, indexed bindings, instanced
// and base-vertex draws, 3D/array textures, sync fences, samplers,
// uniform-block plumbing, per-index state, and unsigned uniforms. The GLES2
// headers do not declare them; ANGLE's libGLESv2 exports the full set.
typedef khronos_int64_t GLint64;
typedef khronos_uint64_t GLuint64;
typedef struct __GLsync* GLsync;
void* APIENTRY glMapBufferRange(GLenum target, GLintptr offset,
                                GLsizeiptr length, GLbitfield access);
GLboolean APIENTRY glUnmapBuffer(GLenum target);
void APIENTRY glFlushMappedBufferRange(GLenum target, GLintptr offset,
                                       GLsizeiptr length);
void APIENTRY glGetBufferPointerv(GLenum target, GLenum pname,
                                  void** params);
void APIENTRY glCopyBufferSubData(GLenum read_target, GLenum write_target,
                                  GLintptr read_offset,
                                  GLintptr write_offset, GLsizeiptr size);
void APIENTRY glBufferStorageEXT(GLenum target, GLsizeiptr size,
                                 const void* data, GLbitfield flags);
void APIENTRY glBindBufferBase(GLenum target, GLuint index, GLuint buffer);
void APIENTRY glBindBufferRange(GLenum target, GLuint index, GLuint buffer,
                                GLintptr offset, GLsizeiptr size);
void APIENTRY glGetIntegeri_v(GLenum target, GLuint index, GLint* data);
void APIENTRY glGetInteger64i_v(GLenum target, GLuint index, GLint64* data);
void APIENTRY glGetInteger64v(GLenum pname, GLint64* data);
void APIENTRY glDrawElementsInstanced(GLenum mode, GLsizei count,
                                      GLenum type, const void* indices,
                                      GLsizei instance_count);
void APIENTRY glDrawArraysInstanced(GLenum mode, GLint first, GLsizei count,
                                    GLsizei instance_count);
void APIENTRY glDrawElementsBaseVertex(GLenum mode, GLsizei count,
                                       GLenum type, const void* indices,
                                       GLint base_vertex);
void APIENTRY glDrawRangeElements(GLenum mode, GLuint start, GLuint end,
                                  GLsizei count, GLenum type,
                                  const void* indices);
void APIENTRY glDrawRangeElementsBaseVertex(GLenum mode, GLuint start,
                                            GLuint end, GLsizei count,
                                            GLenum type,
                                            const void* indices,
                                            GLint base_vertex);
void APIENTRY glDrawElementsInstancedBaseVertex(GLenum mode, GLsizei count,
                                                GLenum type,
                                                const void* indices,
                                                GLsizei instance_count,
                                                GLint base_vertex);
void APIENTRY glVertexAttribIPointer(GLuint index, GLint size, GLenum type,
                                     GLsizei stride, const void* pointer);
void APIENTRY glVertexAttribDivisor(GLuint index, GLuint divisor);
void APIENTRY glVertexAttribI4i(GLuint index, GLint x, GLint y, GLint z,
                                GLint w);
void APIENTRY glVertexAttribI4ui(GLuint index, GLuint x, GLuint y, GLuint z,
                                 GLuint w);
void APIENTRY glVertexAttribI4iv(GLuint index, const GLint* values);
void APIENTRY glVertexAttribI4uiv(GLuint index, const GLuint* values);
void APIENTRY glBlitFramebuffer(GLint src_x0, GLint src_y0, GLint src_x1,
                                GLint src_y1, GLint dst_x0, GLint dst_y0,
                                GLint dst_x1, GLint dst_y1,
                                GLbitfield mask, GLenum filter);
void APIENTRY glReadBuffer(GLenum source);
void APIENTRY glDrawBuffers(GLsizei count, const GLenum* buffers);
void APIENTRY glInvalidateFramebuffer(GLenum target, GLsizei count,
                                      const GLenum* attachments);
void APIENTRY glInvalidateSubFramebuffer(GLenum target, GLsizei count,
                                         const GLenum* attachments, GLint x,
                                         GLint y, GLsizei width,
                                         GLsizei height);
void APIENTRY glTexImage3D(GLenum target, GLint level, GLint internalformat,
                           GLsizei width, GLsizei height, GLsizei depth,
                           GLint border, GLenum format, GLenum type,
                           const void* pixels);
void APIENTRY glTexSubImage3D(GLenum target, GLint level, GLint xoffset,
                              GLint yoffset, GLint zoffset, GLsizei width,
                              GLsizei height, GLsizei depth, GLenum format,
                              GLenum type, const void* pixels);
void APIENTRY glCopyTexSubImage3D(GLenum target, GLint level, GLint xoffset,
                                  GLint yoffset, GLint zoffset, GLint x,
                                  GLint y, GLsizei width, GLsizei height);
void APIENTRY glCompressedTexImage3D(GLenum target, GLint level,
                                     GLenum internalformat, GLsizei width,
                                     GLsizei height, GLsizei depth,
                                     GLint border, GLsizei image_size,
                                     const void* data);
void APIENTRY glCompressedTexSubImage3D(GLenum target, GLint level,
                                        GLint xoffset, GLint yoffset,
                                        GLint zoffset, GLsizei width,
                                        GLsizei height, GLsizei depth,
                                        GLenum format, GLsizei image_size,
                                        const void* data);
GLsync APIENTRY glFenceSync(GLenum condition, GLbitfield flags);
GLenum APIENTRY glClientWaitSync(GLsync sync, GLbitfield flags,
                                 GLuint64 timeout);
void APIENTRY glWaitSync(GLsync sync, GLbitfield flags, GLuint64 timeout);
void APIENTRY glDeleteSync(GLsync sync);
GLboolean APIENTRY glIsSync(GLsync sync);
void APIENTRY glGetSynciv(GLsync sync, GLenum pname, GLsizei count,
                          GLsizei* length, GLint* values);
GLuint APIENTRY glGetUniformBlockIndex(GLuint program,
                                       const GLchar* block_name);
void APIENTRY glUniformBlockBinding(GLuint program, GLuint block_index,
                                    GLuint block_binding);
void APIENTRY glGetActiveUniformBlockiv(GLuint program, GLuint block_index,
                                        GLenum pname, GLint* params);
void APIENTRY glGetActiveUniformBlockName(GLuint program, GLuint block_index,
                                          GLsizei buf_size, GLsizei* length,
                                          GLchar* name);
void APIENTRY glGetUniformIndices(GLuint program, GLsizei uniform_count,
                                  const GLchar* const* uniform_names,
                                  GLuint* uniform_indices);
void APIENTRY glGetActiveUniformsiv(GLuint program, GLsizei uniform_count,
                                    const GLuint* uniform_indices,
                                    GLenum pname, GLint* params);

void APIENTRY glClearBufferfv(GLenum buffer, GLint drawbuffer,
                              const GLfloat* value);
void APIENTRY glClearBufferiv(GLenum buffer, GLint drawbuffer,
                              const GLint* value);
void APIENTRY glClearBufferuiv(GLenum buffer, GLint drawbuffer,
                               const GLuint* value);
void APIENTRY glClearBufferfi(GLenum buffer, GLint drawbuffer, GLfloat depth,
                              GLint stencil);
void APIENTRY glColorMaski(GLuint index, GLboolean red, GLboolean green,
                           GLboolean blue, GLboolean alpha);
void APIENTRY glEnablei(GLenum target, GLuint index);
void APIENTRY glDisablei(GLenum target, GLuint index);
GLboolean APIENTRY glIsEnabledi(GLenum target, GLuint index);
void APIENTRY glUniform1ui(GLint location, GLuint x);
void APIENTRY glUniform2ui(GLint location, GLuint x, GLuint y);
void APIENTRY glUniform3ui(GLint location, GLuint x, GLuint y, GLuint z);
void APIENTRY glUniform4ui(GLint location, GLuint x, GLuint y, GLuint z,
                           GLuint w);
void APIENTRY glUniform1uiv(GLint location, GLsizei count,
                            const GLuint* value);
void APIENTRY glUniform2uiv(GLint location, GLsizei count,
                            const GLuint* value);
void APIENTRY glUniform3uiv(GLint location, GLsizei count,
                            const GLuint* value);
void APIENTRY glUniform4uiv(GLint location, GLsizei count,
                            const GLuint* value);
GLint APIENTRY glGetFragDataLocation(GLuint program, const GLchar* name);
void APIENTRY glGetUniformuiv(GLuint program, GLint location, GLuint* params);
void APIENTRY glGetVertexAttribIiv(GLuint index, GLenum pname, GLint* params);
void APIENTRY glGetVertexAttribIuiv(GLuint index, GLenum pname,
                                    GLuint* params);
void APIENTRY glGetTexLevelParameteriv(GLenum target, GLint level,
                                       GLenum pname, GLint* params);
void APIENTRY glGetTexLevelParameterfv(GLenum target, GLint level,
                                       GLenum pname, GLfloat* params);
void APIENTRY glGetInternalformativ(GLenum target, GLenum internalformat,
                                    GLenum pname, GLsizei count,
                                    GLint* params);
void APIENTRY glProgramParameteri(GLuint program, GLenum pname, GLint value);
void APIENTRY glGetProgramBinary(GLuint program, GLsizei buf_size,
                                 GLsizei* length, GLenum* binary_format,
                                 void* binary);
void APIENTRY glProgramBinary(GLuint program, GLenum binary_format,
                              const void* binary, GLsizei length);
void APIENTRY glTexBuffer(GLenum target, GLenum internalformat,
                          GLuint buffer);
}

#include "native_gles.h"
#include "native_gles_pack_scope.h"

#include "armr_frame_timing.h"
#include "armr_gfx_present.h"
#include "armr_gfx_unpack.h"
#include "armr_gfx_uniform.h"
#include "armr_gfx_pipeline.h"
#include "armr_gfx_state.h"
#include "armr_gfx_queries.h"
#include "armr_gfx_resources.h"
#include "armr_gfx_compute.h"
#include "armr_gfx_sampler.h"
#include "armr_gfx_texture.h"
#include "armr_gfx_compressed.h"
#include "armr_gfx_sync.h"
#include "armr_gfx_draw_buffer.h"
#include "armr_gfx_buffers.h"
#include "armr_gfx_shader_source.h"
#include "armr_gfx_egl.h"

#include "guest_address_space.h"
#include "guest_heap.h"
#include "host_platform.h"
#include "import_registry.h"
#ifdef _WIN32
#include "ui/game_window_messages.h"
#else
#include "host_window.h"

#include <SDL2/SDL.h>
#endif

#include <algorithm>
#include <chrono>
#include <thread>
#include <cerrno>
#include <cstdio>
#include <cwchar>
#include <cstring>
#include <cstdlib>
#include <limits>
#include <new>
#include <cmath>
#include <utility>
#include <vector>

namespace isomr {

struct NativeWindowState {
    std::vector<NativePointerEvent> pointer_events;
    std::vector<NativeKeyEvent> key_events;
    std::vector<NativeWindowStateEvent> state_events;
    std::array<bool, 256> accepted_keys{};
    std::uint64_t last_event_ns = 0;
    bool state_events_enabled = false;
    bool focused = true;
    bool minimized = false;
    std::string input_error;
    std::int32_t last_x = 0;
    std::int32_t last_y = 0;
    std::int32_t last_client_width = 0;
    std::int32_t last_client_height = 0;
    bool pointer_active = false;
    bool saw_touch = false;
    bool close_requested = false;
    // Hosted (ARMR game window) mode: the fixed guest logical surface size.
    // When set, pointer coordinates captured in the display child's client
    // space are transformed into this logical space before they are queued,
    // so the guest always sees stable logical coordinates regardless of how
    // the host scales the presented image. Zero in standalone mode.
    std::int32_t logical_width = 0;
    std::int32_t logical_height = 0;
    // Optional host-shell HWND to notify on first lit frame and on close so
    // the shell can advance its session-state model. No synchronous coupling:
    // the surface only posts; the shell never calls back into the runtime.
#ifdef _WIN32
    HWND host_notify = nullptr;
#else
    // The hosted game-window shell is Windows-only for now.
    void* host_notify = nullptr;
#endif
};

namespace {
// Android release libGLES installs a no-context dispatch table. Do not touch
// the driver, guest memory, or the share group's resources after an explicit
// successful guest EGL unbind. Other threads retain their own real bindings.
thread_local bool g_guest_explicitly_unbound = false;
thread_local bool g_reported_no_context_cleanup = false;

// Thread id compared against owner_thread_id_ (GetCurrentThreadId on
// Windows, the kernel thread id on Linux).
unsigned long OwnerThreadId() {
#ifdef _WIN32
    return GetCurrentThreadId();
#else
    return static_cast<unsigned long>(host::CurrentThreadId());
#endif
}

#ifdef _WIN32
constexpr wchar_t kWindowClassName[] = L"ArmrNativeGlesWindow";
// Fixed-size render-target host used in hosted (ARMR game window) mode. It is
// never shown: the guest renders into its EGL surface, and Present read-backs
// + GDI-blits the frame onto the aspect-fit display child. Keeping it off the
// visible tree keeps the guest logical size fixed while the host scales.
constexpr wchar_t kSurfaceClassName[] = L"ArmrNativeGlesSurface";
constexpr DWORD kWindowStyle =
    WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
#endif
constexpr int kInitialSurfaceWidth = 1280;
constexpr int kInitialSurfaceHeight = 720;
constexpr std::size_t kMaximumPointerEvents = 256;

std::uint64_t SteadyClockNanos() {
    return static_cast<std::uint64_t>(
        std::chrono::duration_cast<std::chrono::nanoseconds>(
            std::chrono::steady_clock::now().time_since_epoch())
            .count());
}

// Distinct order even on clocks whose tick is coarser than the owner queue.
// SDL ticks and Win32 dwTime are unsigned milliseconds; modular subtraction
// handles their wrap. Reject missing/future observations (signed half range).
std::uint32_t ContactSampleAgeMs(std::uint32_t current, std::uint32_t observed) {
    if (!observed) return 0;
    const std::uint32_t age = current - observed;
    return age <= 0x7fffffffU ? age : 0;
}
std::uint64_t NextWindowEventTime(NativeWindowState* state, std::uint32_t age_ms=0) {
    const auto now = SteadyClockNanos();
    const auto age = static_cast<std::uint64_t>(age_ms)*1000000;
    const auto sampled = age <= now ? now-age : now;
    state->last_event_ns = (std::max)(sampled, state->last_event_ns + 1);
    return state->last_event_ns;
}
bool AcceptWindowInput(const NativeWindowState* state) {
    return state && (!state->state_events_enabled ||
                     (state->focused && !state->minimized));
}
void RecordWindowInputError(NativeWindowState* state, std::string message) {
    if (state != nullptr && state->input_error.empty())
        state->input_error = std::move(message);
}

// Sensor contact observations are queued in owner order; Rust owns stable IDs and Android action indexes.
void AppendTouchContact(NativeWindowState* state,NativePointerAction action,
                      std::int64_t device=0,std::int64_t finger=0,
                      float x=0,float y=0,float pressure=0,bool cancel_if_active=false, std::uint32_t age_ms=0) {
    if(!state->state_events_enabled)return;
    if(action==NativePointerAction::kCancel) {
        if(!state->saw_touch)return;
        if(!cancel_if_active)state->saw_touch=false;
    } else if(!std::isfinite(x)||!std::isfinite(y)||!std::isfinite(pressure)||
              x<0||x>1||y<0||y>1||pressure<0||pressure>1)return;
    if(state->pointer_events.size()>=kMaximumPointerEvents){
        RecordWindowInputError(state,"native touch input queue overflowed");return;
    }
    NativePointerEvent e{};
    e.action=action;e.touch_contact=true;e.cancel_if_active=cancel_if_active;e.device=device;e.finger=finger;
    e.normalized_x=x;e.normalized_y=y;e.pressure=pressure;
    e.enqueued_ns=NextWindowEventTime(state,age_ms);
    state->pointer_events.push_back(std::move(e));
    if(action==NativePointerAction::kDown)state->saw_touch=true;
}

// Caller cancels actual pointer capture first, while it still belongs to
// the old focused window. No callbacks run from these event procedures.
void AppendWindowStateEvent(NativeWindowState* state, NativeWindowStateAction action) {
    if (!state || !state->state_events_enabled) return;
    bool changed = false;
    switch (action) {
    case NativeWindowStateAction::kFocusLost:
        changed = state->focused; state->focused = false; break;
    case NativeWindowStateAction::kFocusGained:
        changed = !state->focused; state->focused = true; break;
    case NativeWindowStateAction::kMinimized:
        changed = !state->minimized; state->minimized = true; break;
    case NativeWindowStateAction::kRestored:
        changed = state->minimized; state->minimized = false; break;
    }
    if (!changed) return;
    if (!AcceptWindowInput(state)) state->accepted_keys.fill(false);
    if (state->state_events.size() >= kMaximumPointerEvents) {
        RecordWindowInputError(state, "native GLES window state queue overflowed");
        return;
    }
    state->state_events.push_back({action, NextWindowEventTime(state)});
}

bool AppendPointerEvent(NativeWindowState* state, NativePointerAction action,
                        std::int32_t x, std::int32_t y,
                        std::int32_t client_width,
                        std::int32_t client_height) {
    if (state == nullptr || client_width <= 0 || client_height <= 0) {
        RecordWindowInputError(
            state, "native GLES pointer event has invalid client dimensions");
        return false;
    }
    const auto previous = state->last_event_ns;
    NativePointerEvent event{action, x, y, client_width,
                                   client_height, NextWindowEventTime(state)};
    if (action == NativePointerAction::kMove &&
        !state->pointer_events.empty() &&
        state->pointer_events.back().action == NativePointerAction::kMove &&
        !state->pointer_events.back().touch_contact &&
        (!state->state_events_enabled ||
         state->pointer_events.back().enqueued_ns == previous)) {
        if (state->state_events_enabled) {
            const auto& previous_move = state->pointer_events.back();
            event.history = std::move(state->pointer_events.back().history);
            if (event.history.size() >= 16) event.history.erase(event.history.begin());
            event.history.push_back({previous_move.x,previous_move.y,
                previous_move.client_width,previous_move.client_height,previous_move.enqueued_ns});
        }
        state->pointer_events.back() = std::move(event);
        return true;
    }
    if (state->pointer_events.size() >= kMaximumPointerEvents) {
        RecordWindowInputError(state,
                               "native GLES pointer event queue overflowed");
        return false;
    }
    state->pointer_events.push_back(event);
    return true;
}

bool AppendKeyEvent(NativeWindowState* state, NativeKeyAction action,
                    std::uint32_t code, bool repeat = false) {
    if (state == nullptr) {
        RecordWindowInputError(state, "native GLES key event has no window");
        return false;
    }
    if (!AcceptWindowInput(state)) return true;
    if (state->state_events_enabled && action != NativeKeyAction::kChar) {
        if (code >= state->accepted_keys.size()) return true;
        auto& held = state->accepted_keys[code];
        if (action == NativeKeyAction::kKeyDown) {
            // A key held across deactivation has no new press on regain.
            if (repeat && !held) return true;
            held = true;
        } else {
            if (!held) return true;
            held = false;
        }
    }
    if (state->key_events.size() >= kMaximumPointerEvents) {
        RecordWindowInputError(state,
                               "native GLES key event queue overflowed");
        return false;
    }
    state->key_events.push_back(
        {action, code, NextWindowEventTime(state)});
    return true;
}

#ifdef _WIN32
bool AppendMessagePointerEvent(HWND window, NativeWindowState* state,
                               NativePointerAction action, LPARAM lparam) {
    RECT client{};
    if (!GetClientRect(window, &client) || client.right <= client.left ||
        client.bottom <= client.top) {
        RecordWindowInputError(
            state, "native GLES could not read pointer client dimensions");
        return false;
    }
    const std::int32_t x = static_cast<std::int32_t>(
        static_cast<std::int16_t>(LOWORD(lparam)));
    const std::int32_t y = static_cast<std::int32_t>(
        static_cast<std::int16_t>(HIWORD(lparam)));
    const std::int32_t client_w = client.right - client.left;
    const std::int32_t client_h = client.bottom - client.top;
    // Hosted mode: map display-child client coordinates into the fixed guest
    // logical surface space so the guest sees stable coordinates under host
    // scaling/letterboxing.
    std::int32_t gx = x;
    std::int32_t gy = y;
    if (state != nullptr && state->logical_width > 0 &&
        state->logical_height > 0) {
        gx = static_cast<std::int32_t>(
            (static_cast<std::int64_t>(x) * state->logical_width) / client_w);
        gy = static_cast<std::int32_t>(
            (static_cast<std::int64_t>(y) * state->logical_height) /
            client_h);
        state->last_x = gx;
        state->last_y = gy;
        state->last_client_width = state->logical_width;
        state->last_client_height = state->logical_height;
        return AppendPointerEvent(state, action, gx, gy, state->logical_width,
                                  state->logical_height);
    }
    state->last_x = x;
    state->last_y = y;
    state->last_client_width = client_w;
    state->last_client_height = client_h;
    return AppendPointerEvent(state, action, x, y, client_w, client_h);
}

void CancelActivePointer(HWND window, NativeWindowState* state) {
    if (state == nullptr || !state->pointer_active) return;
    state->pointer_active = false;
    (void)AppendPointerEvent(state, NativePointerAction::kCancel,
                             state->last_x, state->last_y,
                             state->last_client_width,
                             state->last_client_height);
    if (GetCapture() == window && !ReleaseCapture())
        RecordWindowInputError(
            state, "native GLES could not release Win32 pointer capture");
}

LRESULT CALLBACK NativeGlesWindowProcedure(HWND window, UINT message,
                                           WPARAM wparam, LPARAM lparam) {
    if (message == WM_NCCREATE) {
        const auto* create = reinterpret_cast<const CREATESTRUCTW*>(lparam);
        auto* state = create != nullptr
                          ? static_cast<NativeWindowState*>(
                                create->lpCreateParams)
                          : nullptr;
        if (state == nullptr) return FALSE;
        SetLastError(ERROR_SUCCESS);
        if (SetWindowLongPtrW(window, GWLP_USERDATA,
                              reinterpret_cast<LONG_PTR>(state)) == 0 &&
            GetLastError() != ERROR_SUCCESS)
            return FALSE;
    }
    auto* state = reinterpret_cast<NativeWindowState*>(
        GetWindowLongPtrW(window, GWLP_USERDATA));
    switch (message) {
#if defined(WM_POINTERDOWN) && defined(POINTER_FLAG_INCONTACT)
    case WM_POINTERDOWN: case WM_POINTERUPDATE: case WM_POINTERUP: {
        if(!state || !state->state_events_enabled || !AcceptWindowInput(state))break;
        const auto id=GET_POINTERID_WPARAM(wparam);
        // Late binding preserves ordinary mouse controls on older systems.
        using Query=BOOL(WINAPI*)(UINT32,POINTER_TOUCH_INFO*);
        static const Query touch=reinterpret_cast<Query>(GetProcAddress(GetModuleHandleW(L"user32.dll"),"GetPointerTouchInfo"));
        POINTER_TOUCH_INFO info{};
        if(!touch || !touch(id,&info) || info.pointerInfo.pointerType!=PT_TOUCH)break;
        if(info.pointerInfo.pointerFlags&POINTER_FLAG_CANCELED) {
            AppendTouchContact(state,NativePointerAction::kCancel);return 0;
        }
        if(message==WM_POINTERUPDATE && !(info.pointerInfo.pointerFlags&POINTER_FLAG_INCONTACT))return 0;
        POINT pt=info.pointerInfo.ptPixelLocation;RECT box{};
        if(!ScreenToClient(window,&pt)||!GetClientRect(window,&box)||box.right<=1||box.bottom<=1)return 0;
        const auto clamp=[](float v){return v<0?0.0f:v>1?1.0f:v;};
        const auto a=message==WM_POINTERDOWN?NativePointerAction::kDown:
                     message==WM_POINTERUP?NativePointerAction::kUp:NativePointerAction::kMove;
        // Win32 pointer IDs identify active contacts across devices. No device
        // handles or hWnd addresses are exposed to the guest or diagnostics.
        const float pressure=info.touchMask&TOUCH_MASK_PRESSURE?clamp(static_cast<float>(info.pressure)/1024.0f):0.0f;
        AppendTouchContact(state,a,0,id,clamp(static_cast<float>(pt.x)/(box.right-1)),
                           clamp(static_cast<float>(pt.y)/(box.bottom-1)),pressure,false,
                           ContactSampleAgeMs(GetTickCount(),info.pointerInfo.dwTime));
        return 0; // DefWindowProc must not synthesize a second mouse contact.
    }
    case WM_POINTERCAPTURECHANGED:
        if(state && state->state_events_enabled){AppendTouchContact(state,NativePointerAction::kCancel,0,GET_POINTERID_WPARAM(wparam),0,0,0,true);}
        break;
#endif

    case WM_LBUTTONDOWN:
        if (state == nullptr || state->pointer_active) return 0;
        // Focus is best-effort: a background process is often denied
        // Win32 focus, and a touch-first game window still has to receive
        // its pointer events. Log the miss as a plain diagnostic so it
        // cannot fail the event pump; capture remains required.
        (void)SetFocus(window);
        if (GetFocus() != window) {
            std::fprintf(stderr,
                         "ISOMR_INPUT_FOCUS_MISS focus_denied=1\n");
            std::fflush(stderr);
        }
        if (!AcceptWindowInput(state)) return 0;
        (void)SetCapture(window);
        if (GetCapture() != window) {
            RecordWindowInputError(
                state, "native GLES could not capture the Win32 pointer");
            return 0;
        }
        state->pointer_active = true;
        if (!AppendMessagePointerEvent(window, state,
                                       NativePointerAction::kDown, lparam))
            CancelActivePointer(window, state);
        return 0;
    case WM_MOUSEMOVE:
        if (state != nullptr && state->pointer_active)
            (void)AppendMessagePointerEvent(
                window, state, NativePointerAction::kMove, lparam);
        // The display child fills the shell's viewport, so a pointer hovering
        // near the right edge is over this child rather than the shell and the
        // shell never sees its own edge-reveal hit-test. Forward the intent so
        // the floating toolbar can reveal over the game.
        if (state != nullptr && state->host_notify != nullptr &&
            !state->pointer_active) {
            RECT rc{};
            if (GetClientRect(window, &rc)) {
                const int x = static_cast<std::int16_t>(LOWORD(lparam));
                const int edge = (rc.right - rc.left) - 90;
                if (x >= edge)
                    PostMessageW(state->host_notify, kArmrMsgEdgeHover,
                                 static_cast<WPARAM>(x),
                                 static_cast<LPARAM>(
                                     static_cast<std::int16_t>(
                                         HIWORD(lparam))));
            }
        }
        return 0;
    case WM_LBUTTONUP:
        if (state == nullptr || !state->pointer_active) return 0;
        (void)AppendMessagePointerEvent(window, state,
                                        NativePointerAction::kUp, lparam);
        state->pointer_active = false;
        if (GetCapture() == window && !ReleaseCapture())
            RecordWindowInputError(
                state, "native GLES could not release Win32 pointer capture");
        return 0;
    case WM_CHAR:
        // Committed text (already translated, dead-key-aware). wparam is the
        // UTF-16 code unit the guest's text field wants.
        if (state != nullptr)
            (void)AppendKeyEvent(state, NativeKeyAction::kChar,
                                 static_cast<std::uint32_t>(wparam));
        return 0;
    case WM_SYSKEYDOWN:
    case WM_KEYDOWN: {
        // Shell-level window-management accelerators must keep working while
        // the game surface holds keyboard focus. Forward F11, Alt+Enter, and
        // a bare Alt to the host shell for handling and do not also queue
        // them as guest input; every other key goes to the game.
        const DWORD vk = static_cast<DWORD>(wparam);
        const bool alt = (GetKeyState(VK_MENU) & 0x8000) != 0;
        if (state != nullptr && state->host_notify != nullptr &&
            (vk == VK_F11 || (vk == VK_RETURN && alt) || vk == VK_MENU)) {
            PostMessageW(state->host_notify, message, wparam, lparam);
            return 0;
        }
        if (state != nullptr)
            (void)AppendKeyEvent(state, NativeKeyAction::kKeyDown,
                                 static_cast<std::uint32_t>(wparam),
                                 (static_cast<std::uint64_t>(lparam) & (1ULL << 30)) != 0);
        return 0;
    }
    case WM_SYSKEYUP:
    case WM_KEYUP:
        if (state != nullptr)
            (void)AppendKeyEvent(state, NativeKeyAction::kKeyUp,
                                 static_cast<std::uint32_t>(wparam));
        return 0;
    case WM_SETFOCUS:
        AppendWindowStateEvent(state, NativeWindowStateAction::kFocusGained);
        return 0;
    case WM_KILLFOCUS:
        if(state)AppendTouchContact(state,NativePointerAction::kCancel);
        CancelActivePointer(window, state);
        AppendWindowStateEvent(state, NativeWindowStateAction::kFocusLost);
        return 0;
    case kArmrMsgHostSizeState:
        // Hosted top-level WM_SIZE reports genuine shell minimize/restore.
        if (state && state->host_notify != nullptr) {
            if (wparam == SIZE_MINIMIZED) {
                CancelActivePointer(window, state);
                AppendTouchContact(state,NativePointerAction::kCancel);
                AppendWindowStateEvent(state, NativeWindowStateAction::kMinimized);
            } else if (wparam == SIZE_RESTORED || wparam == SIZE_MAXIMIZED) {
                AppendWindowStateEvent(state, NativeWindowStateAction::kRestored);
            }
        }
        return 0;
    case WM_SIZE:
        if (state && state->host_notify == nullptr) {
            if (wparam == SIZE_MINIMIZED) {
                CancelActivePointer(window, state);
                AppendTouchContact(state,NativePointerAction::kCancel);
                AppendWindowStateEvent(state, NativeWindowStateAction::kMinimized);
            } else if (wparam == SIZE_RESTORED || wparam == SIZE_MAXIMIZED) {
                AppendWindowStateEvent(state, NativeWindowStateAction::kRestored);
            }
        }
        break;
    case WM_CAPTURECHANGED:
    case WM_CANCELMODE:
        CancelActivePointer(window, state);
        return 0;
    case WM_CLOSE:
        if(state)AppendTouchContact(state,NativePointerAction::kCancel);
        CancelActivePointer(window, state);
        if (state != nullptr) {
            state->close_requested = true;
            if (state->host_notify != nullptr) {
                // Hosted by the ARMR game window: keep the last genuine frame
                // visible and tell the shell so it can show "Closing…"; the
                // shell owns teardown, so do not hide the surface here.
                PostMessageW(state->host_notify, kArmrMsgClosing, 0, 0);
            } else {
                ShowWindow(window, SW_HIDE);
            }
        }
        return 0;
    case WM_NCDESTROY:
        SetWindowLongPtrW(window, GWLP_USERDATA, 0);
        break;
    default:
        break;
    }
    return DefWindowProcW(window, message, wparam, lparam);
}
#endif  // _WIN32

void SetError(std::string* error, std::string message) {
    if (error != nullptr) *error = std::move(message);
}

#ifdef _WIN32
// Minimal host for the fixed-size EGL render target. It carries no input or
// state — every message defers to DefWindowProc. The window is created
// hidden/off-screen; only its ANGLE surface matters.
LRESULT CALLBACK NativeGlesSurfaceProcedure(HWND window, UINT message,
                                            WPARAM wparam, LPARAM lparam) {
    (void)window;
    return DefWindowProcW(window, message, wparam, lparam);
}

bool EnsureWindowClass(std::string* error) {
    const HINSTANCE instance = GetModuleHandleW(nullptr);
    WNDCLASSW existing{};
    if (GetClassInfoW(instance, kWindowClassName, &existing)) {
        if ((existing.style & CS_OWNDC) == 0) {
            SetError(error,
                     "native GLES window class has no owned device context");
            return false;
        }
    } else {
        WNDCLASSW window_class{};
        window_class.style = CS_OWNDC;
        window_class.lpfnWndProc = NativeGlesWindowProcedure;
        window_class.hInstance = instance;
        window_class.lpszClassName = kWindowClassName;
        if (RegisterClassW(&window_class) == 0 &&
            !(GetLastError() == ERROR_CLASS_ALREADY_EXISTS &&
              GetClassInfoW(instance, kWindowClassName, &existing) &&
              (existing.style & CS_OWNDC) != 0)) {
            SetError(error,
                     "native GLES could not register its Win32 window class");
            return false;
        }
    }
    // The off-screen render-target host shares the same class requirements.
    if (!GetClassInfoW(instance, kSurfaceClassName, &existing)) {
        WNDCLASSW surface_class{};
        surface_class.style = CS_OWNDC;
        surface_class.lpfnWndProc = NativeGlesSurfaceProcedure;
        surface_class.hInstance = instance;
        surface_class.lpszClassName = kSurfaceClassName;
        if (RegisterClassW(&surface_class) == 0 &&
            GetLastError() != ERROR_CLASS_ALREADY_EXISTS) {
            SetError(
                error,
                "native GLES could not register its surface window class");
            return false;
        }
    }
    return true;
}
#endif  // _WIN32

// Optional GLES3/extension state is zero only when an ES2 driver cannot
// recognize its pname. All other driver errors remain guest-visible.
bool PixelState(GLenum pname, GLint& out, bool optional, std::uint32_t& pending) {
    GLint value = 0;
    glGetIntegerv(pname, &value);
    const GLenum e = glGetError();
    if (e == GL_NO_ERROR) { out = value; return true; }
    if (optional && e == GL_INVALID_ENUM) { out = 0; return true; }
    if (pending == 0) pending = e;
    return false;
}

// The Rust table is the only source of native fence identities. The
// driver receives genuine private handles and publishes only scalar state.
std::uint32_t IssueSyncDriver(void*,std::uint32_t op,std::uint64_t native,
        const std::uint64_t* a,std::uint64_t* result,std::int32_t* length,
        std::int32_t* value) noexcept {
    const auto sync=reinterpret_cast<GLsync>(static_cast<std::uintptr_t>(native));
    switch(op) {
        case 0:*result=reinterpret_cast<std::uintptr_t>(glFenceSync(static_cast<GLenum>(a[0]),
            static_cast<GLbitfield>(a[1])));break;
        case 1:*result=glClientWaitSync(sync,static_cast<GLbitfield>(a[1]),static_cast<GLuint64>(a[2]));break;
        case 2:glWaitSync(sync,static_cast<GLbitfield>(a[1]),static_cast<GLuint64>(a[2]));break;
        case 3:glDeleteSync(sync);break;
        case 4:*result=glIsSync(sync)!=GL_FALSE;break;
        case 5:glGetSynciv(sync,static_cast<GLenum>(a[1]),static_cast<GLsizei>(a[2]),length,value);break;
        default:return GL_INVALID_ENUM;
    }
    return glGetError();
}

// Actual KHR fence calls only. The Rust namespace resolves private
// display/sync identities and stages the one scalar output.
bool HasEglExtension(const char* extensions,std::string_view name) {
    if(!extensions)return false;
    std::string_view rest(extensions);
    while(!rest.empty()){
        const auto pos=rest.find(' ');
        if(rest.substr(0,pos)==name)return true;
        if(pos==std::string_view::npos)break;
        rest.remove_prefix(pos+1);
    }
    return false;
}
std::uint32_t IssueEglSyncDriver(void*,std::uint32_t op,std::uint64_t display_raw,
        std::uint64_t sync_raw,std::uint32_t arg,std::uint64_t timeout,
        std::uint64_t* result,std::int32_t* value) noexcept {
    const auto display=reinterpret_cast<EGLDisplay>(static_cast<std::uintptr_t>(display_raw));
    auto sync=reinterpret_cast<void*>(static_cast<std::uintptr_t>(sync_raw));
    const auto* name=armr_egl_sync_name_v1(op);
    const auto proc=name?eglGetProcAddress(name):nullptr;
    if(!proc)return EGL_BAD_ACCESS;
    switch(op){
        case 0:{
            using Fn=void*(EGLAPIENTRY*)(EGLDisplay,EGLenum,const EGLint*);
            const EGLint attrs[]={EGL_NONE};
            *result=reinterpret_cast<std::uintptr_t>(reinterpret_cast<Fn>(proc)(display,arg,attrs));break;
        }
        case 1:{
            using Fn=EGLBoolean(EGLAPIENTRY*)(EGLDisplay,void*);
            *result=reinterpret_cast<Fn>(proc)(display,sync);break;
        }
        case 2:{
            using Fn=EGLint(EGLAPIENTRY*)(EGLDisplay,void*,EGLint,std::uint64_t);
            *result=static_cast<std::uint32_t>(reinterpret_cast<Fn>(proc)(display,sync,static_cast<EGLint>(arg),timeout));break;
        }
        case 3:{
            using Fn=EGLBoolean(EGLAPIENTRY*)(EGLDisplay,void*,EGLint,EGLint*);
            *result=reinterpret_cast<Fn>(proc)(display,sync,static_cast<EGLint>(arg),value);break;
        }
        case 4:{
            using Fn=EGLint(EGLAPIENTRY*)(EGLDisplay,void*,EGLint);
            *result=static_cast<std::uint32_t>(reinterpret_cast<Fn>(proc)(display,sync,static_cast<EGLint>(arg)));break;
        }
        default:return EGL_BAD_PARAMETER;
    }
    if(*result)return EGL_SUCCESS;
    const auto e=eglGetError();
    return e==EGL_SUCCESS?EGL_BAD_ACCESS:e;
}

// Host-owned querying of the actual current context. Rust owns the
// bounded staging, size calculations, nullable/PBO distinction and copy.
template<class Issue>
std::uint32_t RunTextureUpload(GuestAddressSpace* memory, ArmrUnpack3dV1 shape,
                               bool volume, bool nullable, std::uint64_t pixels,
                               std::uint32_t& pending, Issue issue) {
    GLint pbo=0;
    if (!PixelState(0x88ef,pbo,true,pending)) return pending;
    if (!pbo && !(nullable && pixels==0)) {
        if (!PixelState(GL_UNPACK_ALIGNMENT,shape.alignment,false,pending) ||
            !PixelState(0x0cf2,shape.row_length,true,pending) ||
            !PixelState(0x0cf3,shape.skip_rows,true,pending) ||
            !PixelState(0x0cf4,shape.skip_pixels,true,pending) ||
            (volume && (!PixelState(0x806e,shape.image_height,true,pending) ||
                        !PixelState(0x806d,shape.skip_images,true,pending))))
            return pending;
    }
    struct Context {GuestAddressSpace* memory; Issue* issue;};
    Context ctx{memory,&issue};
    const auto driver=[](void* c,const std::uint8_t* data,std::size_t n,
                         std::uint64_t offset,std::uint32_t buffer) noexcept -> std::uint32_t {
        auto& ctx=*static_cast<Context*>(c);
        const void* pixels=buffer?reinterpret_cast<const void*>(static_cast<std::uintptr_t>(offset)):data;
        try {return (*ctx.issue)(pixels,data,n,buffer!=0);}catch(...){return GL_OUT_OF_MEMORY;}
    };
    const auto read=[](void* c,std::uint64_t addr,void* out,std::size_t n) noexcept -> std::int32_t {
        try {return static_cast<Context*>(c)->memory->Read(addr,out,n);}catch(...){return 0;}
    };
    return armr_gles_upload_pixels_v1(shape,pixels,pbo!=0,nullable,&ctx,driver,read);
}

bool FinishTextureUpload(const char* name,std::uint32_t status,
                         std::uint32_t& pending,std::string* error) {
    if(status==ARMR_GLES_BAD_GUEST_MEMORY){
        SetError(error,std::string(name)+" guest pixels are unreadable");
        return false;
    }
    if(pending==0)pending=status;
    return true;
}

// Optional low-overhead developer diagnostics. Never read framebuffer or
// client bytes implicitly to print a trace; capture is a distinct operation.
bool TraceGuestGraphics() {
    static const bool enabled = host::EnvFlag("ARMR_GLES_TRACE");
    return enabled;
}

void LogTextureUpload(const char* kind, std::uint32_t tex, GLint level,
                      GLsizei width, GLsizei height, GLenum format, GLenum type,
                      std::size_t bytes, bool pbo) {
    if (TraceGuestGraphics())
        std::fprintf(stderr, "ARMR_TEXTURE op=%s tex=%u level=%d size=%dx%d format=%x type=%x bytes=%zu pbo=%d\n",
                     kind, tex, level, width, height, format, type, bytes, pbo);
}

void ClearGlErrors() {
    // Private driver probes may clear their own errors, but a lost context
    // must not spin forever in a diagnostic/helper path.
    for (unsigned n=0;n<16;++n) {
        const auto e=glGetError();
        if (!e || e==0x0507 /*GL_CONTEXT_LOST*/) break;
    }
}

bool CheckGlCall(const char* name, std::string* error) {
    const GLenum host_error = glGetError();
    if (host_error == GL_NO_ERROR) return true;
    SetError(error, std::string("host ") + name + " failed with GL error " +
                        std::to_string(host_error));
    return false;
}

#ifdef _WIN32
bool WriteFrameBmp(const wchar_t* path, const char* capture_source,
                   const std::vector<std::uint8_t>& rgba, std::size_t width,
                   std::size_t height, std::string* error) {
    constexpr std::size_t kRgbChannels = 3;
    const std::size_t unpadded_row_bytes = width * kRgbChannels;
    const std::size_t row_bytes = (unpadded_row_bytes + 3U) & ~3U;
    const std::size_t pixel_bytes = row_bytes * height;
    const std::size_t header_bytes =
        sizeof(BITMAPFILEHEADER) + sizeof(BITMAPINFOHEADER);
    if (width > static_cast<std::size_t>((std::numeric_limits<LONG>::max)()) ||
        height >
            static_cast<std::size_t>((std::numeric_limits<LONG>::max)()) ||
        pixel_bytes >
            static_cast<std::size_t>((std::numeric_limits<DWORD>::max)()) -
                header_bytes) {
        SetError(error, "native GLES draw capture is out of BMP range");
        return false;
    }

    BITMAPFILEHEADER file_header{};
    file_header.bfType = 0x4d42;
    file_header.bfOffBits = static_cast<DWORD>(header_bytes);
    file_header.bfSize = static_cast<DWORD>(header_bytes + pixel_bytes);
    BITMAPINFOHEADER info_header{};
    info_header.biSize = sizeof(info_header);
    info_header.biWidth = static_cast<LONG>(width);
    info_header.biHeight = static_cast<LONG>(height);
    info_header.biPlanes = 1;
    info_header.biBitCount = 24;
    info_header.biCompression = BI_RGB;
    info_header.biSizeImage = static_cast<DWORD>(pixel_bytes);

    FILE* file = nullptr;
    if (_wfopen_s(&file, path, L"wb") != 0 || file == nullptr) {
        SetError(error, "native GLES could not open the draw-capture file");
        return false;
    }
    bool ok = std::fwrite(&file_header, sizeof(file_header), 1, file) == 1 &&
              std::fwrite(&info_header, sizeof(info_header), 1, file) == 1;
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
                "height=%zu path=%ls\n",
                capture_source, width, height, path);
    return true;
}

bool CaptureRequestedFrame(const wchar_t* capture_variable,
                           const char* capture_source,
                           const std::vector<std::uint8_t>& rgba,
                           std::size_t width, std::size_t height,
                           std::string* error) {
    constexpr std::size_t kMaximumPathCharacters = 32768;
    std::vector<wchar_t> path(kMaximumPathCharacters, L'\0');
    SetLastError(ERROR_SUCCESS);
    const DWORD path_length = GetEnvironmentVariableW(
        capture_variable, path.data(), static_cast<DWORD>(path.size()));
    if (path_length == 0) {
        const DWORD environment_error = GetLastError();
        if (environment_error == ERROR_SUCCESS ||
            environment_error == ERROR_ENVVAR_NOT_FOUND)
            return true;
        SetError(error, "native GLES could not read the draw-capture path");
        return false;
    }
    if (path_length >= path.size()) {
        SetError(error, "native GLES draw-capture path is too long");
        return false;
    }
    return WriteFrameBmp(path.data(), capture_source, rgba, width, height,
                         error);
}

// Present the read-back default framebuffer to the Win32 window via GDI. The
// caller supplies BGRA pixels (bottom-up, matching glReadPixels order): a
// 32bpp BI_RGB DIB is B,G,R,A so no further conversion is needed. Used when
// the ANGLE window surface's D3D11 present does not composite onto the
// visible HWND so the genuine guest framebuffer still reaches the window.
// The destination is stretched to the target window's client rectangle so a
// fixed-size guest logical surface scales into an aspect-fit display child.
void BlitPixelsToWindow(HDC device_context,
                        const std::uint8_t* bgra,
                        std::int32_t width, std::int32_t height) {
    if (device_context == nullptr || bgra == nullptr || width <= 0 ||
        height <= 0)
        return;
    BITMAPINFO info{};
    info.bmiHeader.biSize = sizeof(info.bmiHeader);
    info.bmiHeader.biWidth = width;
    info.bmiHeader.biHeight = height;  // bottom-up matches glReadPixels order
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    // Stretch the fixed-size guest frame to whatever client area the
    // destination window currently has (the aspect-fit display child).
    int dest_w = width;
    int dest_h = height;
    if (HWND target = WindowFromDC(device_context)) {
        RECT client{};
        if (GetClientRect(target, &client) && client.right > client.left &&
            client.bottom > client.top) {
            dest_w = client.right - client.left;
            dest_h = client.bottom - client.top;
        }
    }
    SetStretchBltMode(device_context, HALFTONE);
    SetBrushOrgEx(device_context, 0, 0, nullptr);
    StretchDIBits(device_context, 0, 0, dest_w, dest_h, 0, 0, width, height,
                  bgra, &info, DIB_RGB_COLORS, SRCCOPY);
}

// DrawElements calls this until capture is requested. A size-only Win32
// lookup keeps the option live without allocating a 32K-wide path per draw.
bool DrawCaptureRequested(bool* requested, std::string* error) {
    if (requested == nullptr) return false;
    *requested = false;
    SetLastError(ERROR_SUCCESS);
    const DWORD needed = GetEnvironmentVariableW(L"ISOMR_DRAW_CAPTURE_BMP", nullptr, 0);
    if (!needed) {
        const DWORD code = GetLastError();
        if (code == ERROR_SUCCESS || code == ERROR_ENVVAR_NOT_FOUND) return true;
        SetError(error, "native GLES could not read the draw-capture path");
        return false;
    }
    if (needed > 32768) {
        SetError(error, "native GLES draw-capture path is too long");
        return false;
    }
    *requested = needed > 1; // includes terminating NUL
    return true;
}

bool RequestedPresentCapture(std::size_t* present,
                             bool* requested,
                             std::string* error) {
    constexpr wchar_t kCapturePresentVariable[] =
        L"ISOMR_PRESENT_CAPTURE_INDEX";
    std::array<wchar_t, 32> text{};
    if (present == nullptr || requested == nullptr) return false;
    *present = 0;
    *requested = false;
    SetLastError(ERROR_SUCCESS);
    const DWORD length = GetEnvironmentVariableW(
        kCapturePresentVariable, text.data(),
        static_cast<DWORD>(text.size()));
    if (length == 0) {
        const DWORD environment_error = GetLastError();
        if (environment_error == ERROR_SUCCESS ||
            environment_error == ERROR_ENVVAR_NOT_FOUND)
            return true;
        SetError(error,
                 "native GLES could not read the present-capture index");
        return false;
    }
    if (length >= text.size()) {
        SetError(error, "native GLES present-capture index is too long");
        return false;
    }
    wchar_t* end = nullptr;
    errno = 0;
    const unsigned long long value = std::wcstoull(text.data(), &end, 10);
    if (errno != 0 || end == text.data() || end == nullptr ||
        *end != L'\0' || value == 0 ||
        value > (std::numeric_limits<std::size_t>::max)()) {
        SetError(error, "native GLES present-capture index is invalid");
        return false;
    }
    *present = static_cast<std::size_t>(value);
    *requested = true;
    return true;
}

// ISOMR_PRESENT_CAPTURE_EVERY=N requests a rolling capture: every Nth present
// writes the framebuffer to ISOMR_PRESENT_CAPTURE_BMP, overwriting the file so
// the current guest screen can be inspected on demand without a restart. A
// present index of N always fires on the Nth present even without the index
// variable. Read once and cached so the hot present path does not re-read the
// environment every frame.
std::size_t RequestedPresentCaptureEvery() {
    static const std::size_t every = [] {
        wchar_t text[16]{};
        SetLastError(ERROR_SUCCESS);
        const DWORD length = GetEnvironmentVariableW(
            L"ISOMR_PRESENT_CAPTURE_EVERY", text,
            static_cast<DWORD>(std::size(text)));
        if (length == 0 || length >= std::size(text)) return std::size_t{0};
        const unsigned long long value = std::wcstoull(text, nullptr, 10);
        if (value == 0 || value > (std::numeric_limits<std::size_t>::max)())
            return std::size_t{0};
        return static_cast<std::size_t>(value);
    }();
    return every;
}
#else
#include "native_gles_posix_helpers.inc"
#endif  // _WIN32

// Float argument `index` of a call. Floats are counted on their own, not
// together with the integer arguments: in glUniform2f(location, x, y) the
// location is in x0, x is float argument 0 and y is float argument 1.
float FloatArgument(const Aarch64ImportRegistry::Registers& registers,
                    std::size_t index) {
    float value = 0.0F;
    static_assert(sizeof(value) <= sizeof(registers.vector[index]));
    std::memcpy(&value, registers.vector[index].data(), sizeof(value));
    return value;
}

}  // namespace

std::atomic<double> NativeGles::process_present_pacing_fps_{0.0};
std::atomic<std::int32_t> NativeGles::process_initial_surface_width_{0};
std::atomic<std::int32_t> NativeGles::process_initial_surface_height_{0};
std::atomic<HWND__*> NativeGles::process_host_window_{nullptr};

void NativeGles::PaceAfterSwap() {
    const double fps=process_present_pacing_fps_.load(std::memory_order_relaxed);
    if (fps<1.0) {
        if (pacing_was_active_.exchange(false,std::memory_order_relaxed))
            (void)armr_present_pacer_delay_ns_v1(present_pacer_.get(),0.0);
        return;
    }
    pacing_was_active_.store(true,std::memory_order_relaxed);
    const auto delay=armr_present_pacer_delay_ns_v1(present_pacer_.get(),fps);
    if (delay) std::this_thread::sleep_for(std::chrono::nanoseconds(delay));
}

static GLenum BufferBindingPname(std::uint32_t target) {
        switch (target) {
            case 0x8892: return 0x8894;  // ARRAY_BUFFER
            case 0x8893: return 0x8895;  // ELEMENT_ARRAY_BUFFER
            case 0x8f36: return 0x8f36;  // COPY_READ_BUFFER
            case 0x8f37: return 0x8f37;  // COPY_WRITE_BUFFER
            case 0x8a11: return 0x8a28;  // UNIFORM_BUFFER
            case 0x88eb: return 0x88ed;  // PIXEL_PACK_BUFFER
            case 0x88ec: return 0x88ef;  // PIXEL_UNPACK_BUFFER
            case 0x8c8e: return 0x8c8f;  // TRANSFORM_FEEDBACK_BUFFER
            case 0x92c0: return 0x92c1;  // ATOMIC_COUNTER_BUFFER
            case 0x90d2: return 0x90d3;  // SHADER_STORAGE_BUFFER
            case 0x8f3f: return 0x8f43;  // DRAW_INDIRECT_BUFFER
            case 0x90ee: return 0x90ef;  // DISPATCH_INDIRECT_BUFFER
            case 0x8c2a: return 0x8c2a;  // TEXTURE_BUFFER_BINDING
            default: return 0;
        }
}

// GLES2 contexts (notably ANGLE) use EXT_map_buffer_range with the OES
// pointer/unmap operations. The Linux driver may negotiate GLES3 even when
// the requested context version was 2. Choose using the *actual* GL version.
static bool HasCoreBufferMapping() {
    const auto* raw = glGetString(GL_VERSION);
    if (!raw) return false;
    const std::string_view version(reinterpret_cast<const char*>(raw));
    return version.starts_with("OpenGL ES 3.") || version.starts_with("OpenGL ES 4.");
}
// Do not use the EGL requested major version, cached guest strings, or a
// non-null proc address as proof of ES3.1 support. The actual current
// driver's GL profile decides whether these core calls may be issued.
static bool HasGles31() {
    if (eglGetCurrentContext()==EGL_NO_CONTEXT) return false;
    const auto* raw=glGetString(GL_VERSION);
    if (!raw) return false;
    std::string_view version(reinterpret_cast<const char*>(raw));
    constexpr std::string_view prefix="OpenGL ES ";
    if (!version.starts_with(prefix)) return false;
    version.remove_prefix(prefix.size());
    return version.size()>=3 && version[1]=='.' &&
        ((version[0]=='3' && version[2]>='1' && version[2]<='9') ||
         (version[0]>='4' && version[0]<='9'));
}
static bool IsPipelineCoreName(std::string_view name) {
    for (std::uint32_t op=0;const char* known=armr_pipeline_name_v1(op);++op)
        if (name==known) return true;
    return false;
}
// Driver-authoritative current pipeline stage; never assume a pipeline
// is selected just because a program name has been created.
static GLuint PipelineProgram(GLenum which) {
    if (!HasGles31()) return 0;
    GLint pipeline=0;
    glGetIntegerv(0x825a /* GL_PROGRAM_PIPELINE_BINDING */, &pipeline);
    if (!pipeline || glGetError()!=GL_NO_ERROR) return 0;
    using Fn=void(APIENTRY*)(GLuint,GLenum,GLint*);
    auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glGetProgramPipelineiv"));
    if (!fn) return 0;
    GLint program=0; fn(static_cast<GLuint>(pipeline),which,&program);
    return glGetError()==GL_NO_ERROR ? static_cast<GLuint>(program) : 0;
}
static bool IsProgramUniformName(std::string_view name) {
    for (std::uint32_t op=0;const char* known=armr_program_uniform_name_v1(op);++op)
        if (name==known) return true;
    return false;
}
static bool IsComputeCoreName(std::string_view name) {
    for (std::uint32_t op=0;const char* known=armr_compute_name_v1(op);++op)
        if (name==known) return true;
    return false;
}
// ES3.0 introduced sampler objects; ES3.2 added the integer-border
// core parameter forms. Generic EGL procedure stubs do not prove support.
static bool HasGlesCoreMinor(char minor) {
    if (eglGetCurrentContext()==EGL_NO_CONTEXT) return false;
    const auto* raw=glGetString(GL_VERSION);
    if (!raw) return false;
    std::string_view version(reinterpret_cast<const char*>(raw));
    constexpr std::string_view prefix="OpenGL ES ";
    if (!version.starts_with(prefix)) return false;
    version.remove_prefix(prefix.size());
    return version.size()>=3 && version[1]=='.' &&
        ((version[0]=='3' && version[2]>=minor && version[2]<='9') ||
         (version[0]>='4' && version[0]<='9'));
}
static bool HasSamplerCore(std::uint32_t op) {
    return HasGlesCoreMinor(op>=ARMR_SAMPLER_IIV?'2':'0');
}
static std::optional<std::uint32_t> DrawBufferCoreOp(std::string_view name) {
    for(std::uint32_t op=0;const char* known=armr_draw_buffer_name_v1(op);++op)
        if(name==known)return op;
    return std::nullopt;
}
static bool HasBufferStorageExtension() {
    if(eglGetCurrentContext()==EGL_NO_CONTEXT || !eglGetProcAddress("glBufferStorageEXT"))return false;
    const auto* raw=glGetString(GL_EXTENSIONS);
    if(!raw)return false;
    std::string_view ext(reinterpret_cast<const char*>(raw));
    constexpr std::string_view wanted="GL_EXT_buffer_storage";
    while(!ext.empty()){
        const auto end=ext.find(' ');
        if(ext.substr(0,end)==wanted)return true;
        if(end==std::string_view::npos)break;
        ext.remove_prefix(end+1);
    }
    return false;
}
static bool HasDrawBufferCore(std::uint32_t op) {
    const auto minor=armr_draw_buffer_minor_v1(op);
    return minor<=2 && HasGlesCoreMinor(static_cast<char>('0'+minor));
}
static std::optional<std::uint32_t> SamplerCoreOp(std::string_view name) {
    for (std::uint32_t op=0;const char* known=armr_sampler_name_v1(op);++op)
        if (name==known) return op;
    return std::nullopt;
}
static void* DriverMapRange(bool core, GLenum target, GLintptr offset,
                            GLsizeiptr length, GLbitfield flags) {
    if (core) return glMapBufferRange(target, offset, length, flags);
    using Fn = void* (APIENTRY*)(GLenum, GLintptr, GLsizeiptr, GLbitfield);
    const auto fn = reinterpret_cast<Fn>(eglGetProcAddress("glMapBufferRangeEXT"));
    return fn ? fn(target, offset, length, flags) : nullptr;
}
static GLboolean DriverUnmap(bool core, GLenum target) {
    if (core) return glUnmapBuffer(target);
    using Fn = GLboolean (APIENTRY*)(GLenum);
    const auto fn = reinterpret_cast<Fn>(eglGetProcAddress("glUnmapBufferOES"));
    return fn ? fn(target) : GL_FALSE;
}
static void* DriverMapPointer(bool core, GLenum target) {
    void* ptr = nullptr;
    if (core) glGetBufferPointerv(target, 0x88bd, &ptr);
    else {
        using Fn = void (APIENTRY*)(GLenum, GLenum, void**);
        const auto fn = reinterpret_cast<Fn>(eglGetProcAddress("glGetBufferPointervOES"));
        if (fn) fn(target, 0x88bd, &ptr);
    }
    return ptr;
}
static bool DriverFlushMap(bool core, GLenum target, GLintptr offset, GLsizeiptr length) {
    if (core) glFlushMappedBufferRange(target, offset, length);
    else {
        using Fn = void (APIENTRY*)(GLenum, GLintptr, GLsizeiptr);
        const auto fn = reinterpret_cast<Fn>(eglGetProcAddress("glFlushMappedBufferRangeEXT"));
        if (!fn) return false;
        fn(target, offset, length);
    }
    return true;
}

void NativeGles::ForgetMappedBufferLocked(std::uint32_t buffer) {
    const auto address = armr_mapped_buffers_remove_v1(mapped_range_buffers_.get(), buffer);
    if (address) heap_->Release(address, nullptr);
}

void NativeGles::ReleaseMappedBuffersLocked() {
    while (const auto address = armr_mapped_buffers_pop_v1(mapped_range_buffers_.get()))
        heap_->Release(address, nullptr);
}

NativeGles::VertexContext::VertexContext() : table(armr_vertex_table_new_v1()) {}
NativeGles::VertexContext::~VertexContext() { armr_vertex_table_drop_v1(table); }

std::shared_ptr<NativeGles::VertexContext> NativeGles::CurrentVertexContext() {
    const auto context = eglGetCurrentContext();
    std::lock_guard lock(vertex_context_mutex_);
    auto& slot = vertex_contexts_[context];
    if (!slot) slot = std::make_shared<VertexContext>();
    return slot;
}

std::size_t NativeGles::vertex_attribute_pointer_count() const {
    std::lock_guard lock(vertex_context_mutex_);
    const auto it = vertex_contexts_.find(eglGetCurrentContext());
    if (it == vertex_contexts_.end()) return 0;
    return armr_vertex_table_count_v1(it->second->table, it->second->vao);
}

// EGL can defer destruction while a context remains current on a thread.
void NativeGles::ReleaseVertexContext(EGLContext old_context) {
    if (old_context == EGL_NO_CONTEXT || old_context == eglGetCurrentContext()) return;
    std::lock_guard lock(vertex_context_mutex_);
    const auto it = vertex_contexts_.find(old_context);
    if (it != vertex_contexts_.end() && it->second->destroy_requested) {
        vertex_contexts_.erase(it);
        ForgetFramebufferContext(old_context);
    }
}

namespace {
// Driver FBO backing the logical default only for an explicit Linux worker
// multisample window. Never expose its name as a guest object.
struct WindowAlias{EGLContext ctx=EGL_NO_CONTEXT;EGLSurface surface=EGL_NO_SURFACE;GLuint fbo=0;};
thread_local WindowAlias active_window_alias;
GLuint WindowDefault(){const auto& a=active_window_alias;
 return a.fbo && eglGetCurrentContext()==a.ctx && eglGetCurrentSurface(EGL_DRAW)==a.surface?a.fbo:0;}
bool LogicalWindowBound(GLenum target){const GLuint n=WindowDefault();if(!n)return false;
 GLint bound=0;glGetIntegerv(target==0x8ca8?0x8caa:GL_FRAMEBUFFER_BINDING,&bound);return n==static_cast<GLuint>(bound);}
}
static std::uint64_t FramebufferScope(EGLContext context) {
    return static_cast<std::uint64_t>(reinterpret_cast<std::uintptr_t>(context));
}

void NativeGles::LatchGuestGlError(std::uint32_t error) {
    if (!error) return;
    const auto scope=FramebufferScope(eglGetCurrentContext());
    if (!scope) return;
    std::lock_guard lock(guest_gl_errors_mutex_);
    armr_gl_errors_latch_v1(guest_gl_errors_.get(),scope,error);
}
void NativeGles::HarvestGuestGlErrors() {
    if (eglGetCurrentContext()==EGL_NO_CONTEXT) return;
    // Native GL has finitely many distinct pending flags. Drain a bounded
    // number at a guest boundary, not in the middle of private driver probes.
    for (unsigned n=0;n<16;++n) {
        const auto e=glGetError();
        if (!e) break;
        LatchGuestGlError(e);
        if (e==0x0507 /*GL_CONTEXT_LOST*/) break;
    }
}
std::uint32_t NativeGles::TakeGuestGlError() {
    const auto scope=FramebufferScope(eglGetCurrentContext());
    if (!scope) return 0;
    std::lock_guard lock(guest_gl_errors_mutex_);
    return armr_gl_errors_take_v1(guest_gl_errors_.get(),scope);
}
void NativeGles::ForgetGuestGlErrors(EGLContext context) {
    if (context==EGL_NO_CONTEXT) return;
    std::lock_guard lock(guest_gl_errors_mutex_);
    armr_gl_errors_forget_v1(guest_gl_errors_.get(),FramebufferScope(context));
}

std::size_t NativeGles::renderbuffer_count() const {
    std::lock_guard lock(render_names_mutex_);
    return armr_render_names_count_v1(render_names_.get(),0);
}
std::size_t NativeGles::framebuffer_count() const {
    const auto scope = FramebufferScope(eglGetCurrentContext());
    if (!scope) return 0;
    std::lock_guard lock(render_names_mutex_);
    return armr_render_names_count_v1(render_names_.get(),scope);
}
std::uint32_t NativeGles::bound_framebuffer() const {
    if (eglGetCurrentContext() == EGL_NO_CONTEXT) return 0;
    GLint current = 0;
    // DRAW/FRAMEBUFFER_BINDING are the same native query for both ES2 and ES3.
    glGetIntegerv(GL_FRAMEBUFFER_BINDING,&current);
    return static_cast<GLuint>(current)==WindowDefault()?0:static_cast<GLuint>(current);
}
void NativeGles::ForgetFramebufferContext(EGLContext context) {
    if (context == EGL_NO_CONTEXT) return;
    ForgetGuestGlErrors(context);
    {
        std::lock_guard lock(pipeline_mutex_);
        armr_render_names_forget_v1(pipeline_names_.get(),FramebufferScope(context));
    }
    std::lock_guard lock(render_names_mutex_);
    armr_render_names_forget_v1(render_names_.get(),FramebufferScope(context));
    if (screen_fbo_context_ == context) {
        screen_fbo_ = 0;
        screen_fbo_context_ = EGL_NO_CONTEXT;
        screen_fbo_attached_ = false;
    }
}
bool NativeGles::ReadRenderBinding(std::uint32_t pname,std::uint32_t* output,
                                  std::string* error) {
    GLint current = 0;
    ClearGlErrors();
    glGetIntegerv(pname,&current);
    if (!CheckGlCall("native render object binding query",error)) return false;
    *output = (pname==GL_FRAMEBUFFER_BINDING||pname==0x8caa) && static_cast<GLuint>(current)==WindowDefault()?0:static_cast<GLuint>(current);
    return true;
}
bool NativeGles::DeleteCurrentRenderObjects(bool framebuffer,std::string* error) {
    const auto context = eglGetCurrentContext();
    if (framebuffer && context == EGL_NO_CONTEXT) return true;
    const auto scope = framebuffer ? FramebufferScope(context) : 0;
    std::lock_guard lock(render_names_mutex_);
    const auto count = armr_render_names_count_v1(render_names_.get(),scope);
    if (!count) return true;
    std::vector<GLuint> names(count);
    const auto copied = armr_render_names_copy_v1(render_names_.get(),scope,names.data(),count);
    if (copied != count) {
        SetError(error,"native render object cleanup lost its owned names");
        return false;
    }
    ClearGlErrors();
    if (framebuffer) glDeleteFramebuffers(static_cast<GLsizei>(count),names.data());
    else glDeleteRenderbuffers(static_cast<GLsizei>(count),names.data());
    if (!CheckGlCall(framebuffer ? "glDeleteFramebuffers" : "glDeleteRenderbuffers",error))
        return false;
    armr_render_names_forget_v1(render_names_.get(),scope);
    if (framebuffer && screen_fbo_context_ == context) {
        screen_fbo_ = 0;
        screen_fbo_context_ = EGL_NO_CONTEXT;
        screen_fbo_attached_ = false;
    }
    return true;
}

std::uint32_t NativeGles::CurrentProgram() const {
    if (eglGetCurrentContext()==EGL_NO_CONTEXT) return 0;
    GLint value=0;
    glGetIntegerv(GL_CURRENT_PROGRAM,&value);
    return static_cast<std::uint32_t>(value);
}
std::uint32_t NativeGles::CurrentVertexProgram() const {
    const auto monolithic=CurrentProgram();
    return monolithic ? monolithic : PipelineProgram(GL_VERTEX_SHADER);
}
bool NativeGles::DeleteCurrentPipelines(std::string* error) {
    const auto scope=FramebufferScope(eglGetCurrentContext());
    if (!scope) return true;
    std::lock_guard lock(pipeline_mutex_);
    const auto count=armr_render_names_count_v1(pipeline_names_.get(),scope);
    if (!count) return true;
    std::vector<GLuint> names(count);
    names.resize(armr_render_names_copy_v1(pipeline_names_.get(),scope,names.data(),names.size()));
    using Fn=void(APIENTRY*)(GLsizei,const GLuint*);
    auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glDeleteProgramPipelines"));
    if (!fn) {SetError(error,"native GLES pipeline teardown procedure unavailable");return false;}
    ClearGlErrors();
    fn(static_cast<GLsizei>(names.size()),names.data());
    if (!CheckGlCall("glDeleteProgramPipelines shutdown",error))return false;
    armr_render_names_forget_v1(pipeline_names_.get(),scope);
    return true;
}
std::vector<std::uint32_t> NativeGles::ShaderObjectNamesLocked(std::uint32_t kind,bool pending) const {
    const auto count=armr_shader_objects_count_v1(shader_objects_.get(),kind,pending);
    std::vector<std::uint32_t> names(count);
    names.resize(armr_shader_objects_copy_v1(shader_objects_.get(),kind,pending,names.data(),names.size()));
    return names;
}
bool NativeGles::RetireShaderObjectLocked(std::uint32_t kind,std::uint32_t name) const {
    if (armr_shader_objects_state_v1(shader_objects_.get(),kind,name)!=2 ||
        eglGetCurrentContext()==EGL_NO_CONTEXT) return false;
    const auto alive=kind==ARMR_PROGRAM_OBJECT ? glIsProgram(name) : glIsShader(name);
    if (alive) return false;
    armr_shader_objects_remove_v1(shader_objects_.get(),kind,name);
    return true;
}
void NativeGles::SweepShaderObjectsLocked(std::uint32_t kind) const {
    if (eglGetCurrentContext()==EGL_NO_CONTEXT) return;
    for (const auto name:ShaderObjectNamesLocked(kind,true))
        (void)RetireShaderObjectLocked(kind,name);
}
bool NativeGles::OwnsShaderObject(std::uint32_t kind,std::uint32_t name) const {
    std::lock_guard lock(shader_objects_mutex_);
    const auto state=armr_shader_objects_state_v1(shader_objects_.get(),kind,name);
    if (!state) return false;
    if (state==2 && RetireShaderObjectLocked(kind,name)) {
        if (kind==ARMR_PROGRAM_OBJECT) SweepShaderObjectsLocked(ARMR_SHADER_OBJECT);
        return false;
    }
    return true;
}
bool NativeGles::OwnsShader(std::uint32_t name) const {
    return OwnsShaderObject(ARMR_SHADER_OBJECT,name);
}
bool NativeGles::OwnsProgram(std::uint32_t name) const {
    return OwnsShaderObject(ARMR_PROGRAM_OBJECT,name);
}
std::size_t NativeGles::shader_count() const {
    std::lock_guard lock(shader_objects_mutex_);
    SweepShaderObjectsLocked(ARMR_PROGRAM_OBJECT);
    SweepShaderObjectsLocked(ARMR_SHADER_OBJECT);
    return armr_shader_objects_count_v1(shader_objects_.get(),ARMR_SHADER_OBJECT,0);
}
std::size_t NativeGles::program_count() const {
    std::lock_guard lock(shader_objects_mutex_);
    SweepShaderObjectsLocked(ARMR_PROGRAM_OBJECT);
    SweepShaderObjectsLocked(ARMR_SHADER_OBJECT);
    return armr_shader_objects_count_v1(shader_objects_.get(),ARMR_PROGRAM_OBJECT,0);
}

NativeGles::NativeGles(GuestHeap* heap, GuestAddressSpace* memory)
    : heap_(heap), memory_(memory),
      present_pacer_(armr_present_pacer_new_v1(),armr_present_pacer_drop_v1),
      guest_gl_errors_(armr_gl_errors_new_v1(),armr_gl_errors_drop_v1),
      texture_objects_(armr_textures_new_v1(),armr_textures_drop_v1),
      texture_levels_(armr_texture_levels_new_v1(), armr_texture_levels_drop_v1),
      mapped_range_buffers_(armr_mapped_buffers_new_v1(), armr_mapped_buffers_drop_v1),
      guest_buffers_(armr_gl_buffers_new_v1(),armr_gl_buffers_drop_v1),
      guest_egl_state_(armr_egl_state_new_v1(),armr_egl_state_drop_v1),
      sync_objects_(armr_syncs_new_v1(),armr_syncs_drop_v1),
      samplers_(armr_samplers_new_v1(), armr_samplers_drop_v1),
      render_names_(armr_render_names_new_v1(), armr_render_names_drop_v1),
      shader_objects_(armr_shader_objects_new_v1(), armr_shader_objects_drop_v1),
      pipeline_names_(armr_render_names_new_v1(), armr_render_names_drop_v1) {}

bool NativeGles::InitializeEglNamespace(std::string* error) {
    const char* extensions=eglQueryString(display_,EGL_EXTENSIONS);
    egl_fence_sync_available_=HasEglExtension(extensions,"EGL_KHR_fence_sync");
    for(std::uint32_t op=0;op<4&&egl_fence_sync_available_;++op)
        egl_fence_sync_available_=eglGetProcAddress(armr_egl_sync_name_v1(op))!=nullptr;
    egl_wait_sync_available_=egl_fence_sync_available_&&HasEglExtension(extensions,"EGL_KHR_wait_sync")&&
        eglGetProcAddress("eglWaitSyncKHR")!=nullptr;
    if(!extensions)(void)eglGetError();
    const auto* state=guest_egl_state_.get();
    const auto display=armr_egl_add_v2(state,ARMR_EGL_DISPLAY_OBJECT,reinterpret_cast<std::uint64_t>(display_),ARMR_EGL_ROOT);
    const auto config=armr_egl_add_v2(state,ARMR_EGL_CONFIG_OBJECT,reinterpret_cast<std::uint64_t>(config_),ARMR_EGL_ROOT);
    const auto context=armr_egl_add_v2(state,ARMR_EGL_CONTEXT_OBJECT,reinterpret_cast<std::uint64_t>(rendering_context_),ARMR_EGL_ROOT);
    const auto surface=armr_egl_add_v2(state,ARMR_EGL_SURFACE_OBJECT,reinterpret_cast<std::uint64_t>(surface_),ARMR_EGL_ROOT|ARMR_EGL_WINDOW);
    if(!display||!config||!context||!surface||!armr_egl_prepare_binding_v2(state,context,surface)){
        SetError(error,"native EGL could not reserve guest handle namespace");
        return false;
    }
    armr_egl_bind_v2(state,context,surface);
    return true;
}

bool NativeGles::EnableGuestOwnerEgl(std::string* error) {
    std::scoped_lock lock(guest_egl_mutex_);
    if(!initialized_||OwnerThreadId()!=owner_thread_id_||!is_current()||
       !armr_egl_deactivate_v3(guest_egl_state_.get())){
        SetError(error,"owner EGL mode requires an unoccupied actual host EGL root");
        return false;
    }
    guest_owner_egl_=true;
    return true;
}

bool NativeGles::RestoreHostOwnerEgl(std::string* error) {
    std::scoped_lock lock(guest_egl_mutex_);
    if(!guest_owner_egl_)return true;
    if(OwnerThreadId()!=owner_thread_id_||armr_egl_active_v3(guest_egl_state_.get())){
        SetError(error,"owner EGL guest must logically terminate after retiring its actual objects");
        return false;
    }
    const auto state=guest_egl_state_.get();
    const auto context=armr_egl_current_v2(state,ARMR_EGL_CONTEXT_OBJECT,reinterpret_cast<std::uint64_t>(rendering_context_));
    const auto surface=armr_egl_current_v2(state,ARMR_EGL_SURFACE_OBJECT,reinterpret_cast<std::uint64_t>(surface_));
    const auto previous=eglGetCurrentContext();
    if(!context||!surface||!armr_egl_prepare_binding_v2(state,context,surface)||
        !eglBindAPI(EGL_OPENGL_ES_API)||!eglMakeCurrent(display_,surface_,surface_,rendering_context_)){
        SetError(error,"could not restore private host owner EGL context");
        return false;
    }
    armr_egl_bind_v2(state,context,surface);
    ReleaseVertexContext(previous);
    return true;
}

NativeGles::~NativeGles() {
    if (shutdown_) return;
    const bool owns_host_objects =
        window_state_ != nullptr || window_ != nullptr ||
        device_context_ != nullptr || display_ != EGL_NO_DISPLAY ||
        surface_ != EGL_NO_SURFACE ||
        rendering_context_ != EGL_NO_CONTEXT;
    if (owns_host_objects &&
        (owner_thread_id_ == 0 ||
         owner_thread_id_ != OwnerThreadId())) {
        // A live HWND may still dispatch through GWLP_USERDATA. Leaking the
        // state and host handles is the only safe destructor fallback because
        // destruction cannot report or recover from a foreign owner thread.
        (void)window_state_.release();
        return;
    }
    std::string ignored;
    if (Shutdown(&ignored)) return;
    (void)DeleteGuestEglSyncs(&ignored);
    if (rendering_context_ != EGL_NO_CONTEXT &&
        eglGetCurrentContext() == rendering_context_) {
        (void)DeleteCurrentSyncObjects(&ignored);
        (void)DeletePrograms(&ignored);
        (void)DeleteShaders(&ignored);
        (void)DeleteCurrentRenderObjects(true,&ignored);
        (void)DeleteCurrentRenderObjects(false,&ignored);
        (void)DeleteCurrentTextures(&ignored);
        (void)eglMakeCurrent(display_, EGL_NO_SURFACE, EGL_NO_SURFACE,
                             EGL_NO_CONTEXT);
    }
    if (heap_ != nullptr) {
        for (std::uint64_t& address : string_guest_addresses_) {
            if (address == 0) continue;
            (void)heap_->Release(address, &ignored);
            address = 0;
        }
    }
#ifdef _WIN32
    if (!DestroyHostObjects(&ignored) && window_ != nullptr &&
        window_state_ != nullptr && IsWindow(window_) &&
        reinterpret_cast<NativeWindowState*>(
            GetWindowLongPtrW(window_, GWLP_USERDATA)) ==
            window_state_.get()) {
        (void)window_state_.release();
    }
#else
    (void)DestroyHostObjects(&ignored);
#endif
    if (heap_) {
        std::lock_guard map_lock(mapped_range_mutex_);
        ReleaseMappedBuffersLocked();
        armr_gl_buffers_forget_v1(guest_buffers_.get());
    }
}

#ifdef _WIN32
bool NativeGles::Initialize(std::string* error) {
    if (initialized_ || shutdown_) {
        SetError(error, shutdown_ ? "native GLES is already shut down"
                                  : "native GLES is already initialized");
        return false;
    }
    if (heap_ == nullptr || memory_ == nullptr) {
        SetError(error, "native GLES guest memory is unavailable");
        return false;
    }
    if (eglGetCurrentContext() != EGL_NO_CONTEXT) {
        SetError(error,
                 "native GLES initialization found a foreign current context");
        return false;
    }
    if (!EnsureWindowClass(error)) return false;

    const std::int32_t logical_width =
        process_initial_surface_width_.load(std::memory_order_relaxed) > 0
            ? process_initial_surface_width_.load(std::memory_order_relaxed)
            : kInitialSurfaceWidth;
    const std::int32_t logical_height =
        process_initial_surface_height_.load(std::memory_order_relaxed) > 0
            ? process_initial_surface_height_.load(std::memory_order_relaxed)
            : kInitialSurfaceHeight;
    const HWND host_window =
        process_host_window_.load(std::memory_order_relaxed);
    hosted_ = host_window != nullptr;

    RECT window_rectangle{0, 0, logical_width, logical_height};
    if (!hosted_ &&
        !AdjustWindowRectEx(&window_rectangle, kWindowStyle, FALSE, 0)) {
        SetError(error, "native GLES could not size its Win32 window");
        return false;
    }
    window_state_ = std::make_unique<NativeWindowState>();
    owner_thread_id_ = OwnerThreadId();
    if (hosted_) {
        // The display child is the input + GDI present target, aspect-fit by
        // the host shell. The guest still sees the fixed logical size.
        window_state_->logical_width = logical_width;
        window_state_->logical_height = logical_height;
        window_state_->host_notify = host_window;
        window_ = CreateWindowExW(
            0, kWindowClassName, L"ARMR",
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS, 0, 0, logical_width,
            logical_height, host_window, nullptr, GetModuleHandleW(nullptr),
            window_state_.get());
        if (window_ == nullptr) {
            window_state_.reset();
            owner_thread_id_ = 0;
            SetError(
                error,
                "native GLES could not create its hosted display window");
            return false;
        }
        // The EGL render target lives on a fixed-size window parked off the
        // visible client area so the guest logical surface never resizes.
        surface_window_ = CreateWindowExW(
            0, kSurfaceClassName, L"", WS_CHILD | WS_VISIBLE,
            -(logical_width + 64), 0, logical_width, logical_height, window_,
            nullptr, GetModuleHandleW(nullptr), nullptr);
        if (surface_window_ == nullptr) {
            SetError(
                error,
                "native GLES could not create its fixed render-target host");
            DestroyHostObjects();
            return false;
        }
    } else {
        window_ = CreateWindowExW(
            0, kWindowClassName, L"ARMR", kWindowStyle,
            CW_USEDEFAULT, CW_USEDEFAULT,
            window_rectangle.right - window_rectangle.left,
            window_rectangle.bottom - window_rectangle.top, nullptr, nullptr,
            GetModuleHandleW(nullptr), window_state_.get());
        if (window_ == nullptr) {
            window_state_.reset();
            owner_thread_id_ = 0;
            SetError(error,
                     "native GLES could not create its Win32 context window");
            return false;
        }
        surface_window_ = window_;
    }
    device_context_ = GetDC(window_);
    if (device_context_ == nullptr) {
        SetError(error, "native GLES could not acquire a Win32 device context");
        DestroyHostObjects();
        return false;
    }

    const char* client_extensions =
        eglQueryString(EGL_NO_DISPLAY, EGL_EXTENSIONS);
    if (client_extensions == nullptr ||
        std::strstr(client_extensions, "EGL_ANGLE_platform_angle") ==
            nullptr) {
        SetError(error,
                 "native GLES requires ANGLE platform display support");
        DestroyHostObjects();
        return false;
    }
    const auto get_platform_display =
        reinterpret_cast<PFNEGLGETPLATFORMDISPLAYEXTPROC>(
            eglGetProcAddress("eglGetPlatformDisplayEXT"));
    if (get_platform_display == nullptr) {
        SetError(error,
                 "native GLES could not resolve ANGLE platform display");
        DestroyHostObjects();
        return false;
    }
    const EGLint display_attributes[] = {
        EGL_PLATFORM_ANGLE_TYPE_ANGLE,
        EGL_PLATFORM_ANGLE_TYPE_D3D11_ANGLE,
        EGL_PLATFORM_ANGLE_DEVICE_TYPE_ANGLE,
        EGL_PLATFORM_ANGLE_DEVICE_TYPE_HARDWARE_ANGLE,
        EGL_NONE};
    display_ = get_platform_display(
        EGL_PLATFORM_ANGLE_ANGLE,
        reinterpret_cast<void*>(device_context_), display_attributes);
    EGLint major = 0;
    EGLint minor = 0;
    if (display_ == EGL_NO_DISPLAY ||
        eglInitialize(display_, &major, &minor) != EGL_TRUE) {
        SetError(error,
                 "native GLES could not initialize ANGLE D3D11 hardware");
        DestroyHostObjects();
        return false;
    }
    guest_egl_major_ = std::min<EGLint>(major,1);
    guest_egl_minor_ = major>1 ? 4 : std::min<EGLint>(minor,4);
    if (eglBindAPI(EGL_OPENGL_ES_API) != EGL_TRUE) {
        SetError(error, "native GLES could not bind the OpenGL ES API");
        DestroyHostObjects();
        return false;
    }
    const EGLint config_attributes[] = {
        EGL_SURFACE_TYPE, EGL_WINDOW_BIT | EGL_PBUFFER_BIT,
        EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT,
        EGL_RED_SIZE, 8,
        EGL_GREEN_SIZE, 8,
        EGL_BLUE_SIZE, 8,
        EGL_ALPHA_SIZE, 8,
        EGL_DEPTH_SIZE, 24,
        EGL_STENCIL_SIZE, 8,
        EGL_NONE};
    EGLint config_count = 0;
    if (eglChooseConfig(display_, config_attributes, &config_, 1,
                        &config_count) != EGL_TRUE ||
        config_count != 1 || config_ == nullptr) {
        SetError(error,
                 "native GLES could not choose an ANGLE window config");
        DestroyHostObjects();
        return false;
    }
    surface_ = eglCreateWindowSurface(display_, config_, surface_window_,
                                      nullptr);
    if (surface_ == EGL_NO_SURFACE) {
        SetError(error,
                 "native GLES could not create its ANGLE window surface");
        DestroyHostObjects();
        return false;
    }
    EGLint surface_width = 0;
    EGLint surface_height = 0;
    if (eglQuerySurface(display_, surface_, EGL_WIDTH, &surface_width) !=
            EGL_TRUE ||
        eglQuerySurface(display_, surface_, EGL_HEIGHT, &surface_height) !=
            EGL_TRUE ||
        surface_width <= 0 || surface_height <= 0 ||
        surface_width > 4096 || surface_height > 4096) {
        SetError(error,
                 "native GLES could not verify its bounded ANGLE surface");
        DestroyHostObjects();
        return false;
    }
    surface_width_ = static_cast<std::int32_t>(surface_width);
    surface_height_ = static_cast<std::int32_t>(surface_height);
    const EGLint context_attributes[] = {
        EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE};
    rendering_context_ = eglCreateContext(
        display_, config_, EGL_NO_CONTEXT, context_attributes);
    if (rendering_context_ == EGL_NO_CONTEXT) {
        SetError(error,
                 "native GLES could not create its ANGLE ES2 context");
        DestroyHostObjects();
        return false;
    }
    if (eglMakeCurrent(display_, surface_, surface_, rendering_context_) !=
        EGL_TRUE) {
        SetError(error,
                 "native GLES could not make its ANGLE context current");
        DestroyHostObjects();
        return false;
    }
    if (eglSwapInterval(display_, 1) != EGL_TRUE) {
        SetError(error, "native GLES could not set its ANGLE swap interval");
        DestroyHostObjects();
        return false;
    }
    GLboolean initial_depth_mask = GL_FALSE;
    ClearGlErrors();
    glGetBooleanv(GL_DEPTH_WRITEMASK, &initial_depth_mask);
    glDepthMask(GL_TRUE);
    glClearDepthf(1.0F);
    glClear(GL_DEPTH_BUFFER_BIT);
    glDepthMask(initial_depth_mask);
    if (!CheckGlCall("initial ANGLE depth clear", error)) {
        DestroyHostObjects();
        return false;
    }
    // On Android the GLSurfaceView/EGL surface sizing sets the initial
    // viewport after the surface becomes current; nothing else does it,
    // and a degenerate 0x0 viewport clips every guest draw to nothing.
    ClearGlErrors();
    glViewport(0, 0, static_cast<GLsizei>(surface_width_),
               static_cast<GLsizei>(surface_height_));
    if (!CheckGlCall("initial ANGLE viewport", error)) {
        DestroyHostObjects();
        return false;
    }
    // The ANGLE window surface's D3D11 present does not composite onto the
    // visible HWND on this path, so present the read-back default framebuffer
    // to the window via GDI as well. ISOMR_GDI_PRESENT=0 disables it.
    {
        wchar_t present_flag[8] = {0};
        const DWORD flag_length = GetEnvironmentVariableW(
            L"ISOMR_GDI_PRESENT", present_flag, 8);
        gdi_present_ = !(flag_length > 0 && present_flag[0] == L'0');
        std::fprintf(stderr, "ISOMR_GDI_PRESENT active=%d\n",
                     gdi_present_ ? 1 : 0);
        std::fflush(stderr);
    }
    hardware_accelerated_ = true;
    if(!InitializeEglNamespace(error)){DestroyHostObjects();return false;}
    initialized_ = true;
    return true;
}
#endif  // _WIN32: the POSIX Initialize is in native_gles_posix.inc

bool NativeGles::RegisterImports(Aarch64ImportRegistry* registry,
                                 std::string* error) {
    if (!initialized_ || shutdown_ || registry == nullptr) {
        SetError(error, "native GLES is unavailable for import registration");
        return false;
    }
    if (!registry->Register(
            "glGetString",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                std::uint64_t result = 0;
                if (!GetString(static_cast<std::uint32_t>((*registers)[0]),
                               &result, dispatch_error)) {
                    (*registers)[0] = 0;
                    return false;
                }
                (*registers)[0] = result;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glGetStringi",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                std::uint64_t result = 0;
                if (!GetStringIndexed(
                        static_cast<std::uint32_t>((*registers)[0]),
                        static_cast<std::uint32_t>((*registers)[1]),
                        &result, dispatch_error)) {
                    (*registers)[0] = 0;
                    return false;
                }
                (*registers)[0] = result;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glActiveTexture",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t texture =
                    static_cast<std::uint32_t>((*registers)[0]);
                (*registers)[0] = 0;
                return ActiveTexture(texture, dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glGenRenderbuffers",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint64_t count = (*registers)[0];
                const std::uint64_t output = (*registers)[1];
                (*registers)[0] = 0;
                return GenerateRenderbuffers(count, output, dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glBindRenderbuffer",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t target =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::uint32_t renderbuffer =
                    static_cast<std::uint32_t>((*registers)[1]);
                (*registers)[0] = 0;
                return BindRenderbuffer(target, renderbuffer,
                                        dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glRenderbufferStorage",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t target =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::uint32_t internal_format =
                    static_cast<std::uint32_t>((*registers)[1]);
                const std::int32_t width =
                    static_cast<std::int32_t>((*registers)[2]);
                const std::int32_t height =
                    static_cast<std::int32_t>((*registers)[3]);
                (*registers)[0] = 0;
                return RenderbufferStorage(target, internal_format, width,
                                           height, dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glDeleteRenderbuffers",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint64_t count = (*registers)[0];
                const std::uint64_t input = (*registers)[1];
                (*registers)[0] = 0;
                return DeleteRenderbuffers(count, input, dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glGenFramebuffers",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint64_t count = (*registers)[0];
                const std::uint64_t output = (*registers)[1];
                (*registers)[0] = 0;
                return GenerateFramebuffers(count, output, dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glBindFramebuffer",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t target =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::uint32_t framebuffer =
                    static_cast<std::uint32_t>((*registers)[1]);
                (*registers)[0] = 0;
                return BindFramebuffer(target, framebuffer, dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glFramebufferTexture2D",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t target =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::uint32_t attachment =
                    static_cast<std::uint32_t>((*registers)[1]);
                const std::uint32_t texture_target =
                    static_cast<std::uint32_t>((*registers)[2]);
                const std::uint32_t texture =
                    static_cast<std::uint32_t>((*registers)[3]);
                const std::int32_t level =
                    static_cast<std::int32_t>((*registers)[4]);
                (*registers)[0] = 0;
                return FramebufferTexture2d(target, attachment,
                                            texture_target, texture, level,
                                            dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glFramebufferRenderbuffer",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t target =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::uint32_t attachment =
                    static_cast<std::uint32_t>((*registers)[1]);
                const std::uint32_t renderbuffer_target =
                    static_cast<std::uint32_t>((*registers)[2]);
                const std::uint32_t renderbuffer =
                    static_cast<std::uint32_t>((*registers)[3]);
                (*registers)[0] = 0;
                return FramebufferRenderbuffer(
                    target, attachment, renderbuffer_target, renderbuffer,
                    dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glCheckFramebufferStatus",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t target =
                    static_cast<std::uint32_t>((*registers)[0]);
                std::uint64_t result = 0;
                if (!CheckFramebufferStatus(target, &result,
                                            dispatch_error)) {
                    (*registers)[0] = 0;
                    return false;
                }
                (*registers)[0] = result;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glDeleteFramebuffers",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint64_t count = (*registers)[0];
                const std::uint64_t input = (*registers)[1];
                (*registers)[0] = 0;
                return DeleteFramebuffers(count, input, dispatch_error);
            },
            error))
        return false;



    if (!registry->Register(
            "glEnable",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t capability =
                    static_cast<std::uint32_t>((*registers)[0]);
                (*registers)[0] = 0;
                return SetCapability(capability, true, dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glDisable",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t capability =
                    static_cast<std::uint32_t>((*registers)[0]);
                (*registers)[0] = 0;
                return SetCapability(capability, false, dispatch_error);
            },
            error))
        return false;


    if (!registry->Register(
            "glEnableVertexAttribArray",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t index =
                    static_cast<std::uint32_t>((*registers)[0]);
                (*registers)[0] = 0;
                return SetVertexAttributeArray(index, true, dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glDisableVertexAttribArray",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t index =
                    static_cast<std::uint32_t>((*registers)[0]);
                (*registers)[0] = 0;
                return SetVertexAttributeArray(index, false, dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glVertexAttribPointer",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t index =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::int32_t size =
                    static_cast<std::int32_t>((*registers)[1]);
                const std::uint32_t type =
                    static_cast<std::uint32_t>((*registers)[2]);
                const bool normalized =
                    static_cast<std::uint8_t>((*registers)[3]) != 0;
                const std::int32_t stride =
                    static_cast<std::int32_t>((*registers)[4]);
                const std::uint64_t pointer = (*registers)[5];
                (*registers)[0] = 0;
                return VertexAttributePointer(index, size, type, normalized,
                                              stride, pointer,
                                              dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glVertexAttrib2fv",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t index =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::uint64_t values = (*registers)[1];
                (*registers)[0] = 0;
                return VertexAttribute2fv(index, values, dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glVertexAttrib3fv",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t index =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::uint64_t values = (*registers)[1];
                (*registers)[0] = 0;
                return VertexAttribute3fv(index, values, dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glVertexAttrib4fv",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t index =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::uint64_t values = (*registers)[1];
                (*registers)[0] = 0;
                return VertexAttribute4fv(index, values, dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glPixelStorei",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t name =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::int32_t value =
                    static_cast<std::int32_t>((*registers)[1]);
                (*registers)[0] = 0;
                return PixelStore(name, value, dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glTexImage2D",
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* dispatch_error) {
            const std::uint32_t target =
                static_cast<std::uint32_t>((*registers)[0]);
            const std::int32_t level =
                static_cast<std::int32_t>((*registers)[1]);
            const std::int32_t internal_format =
                static_cast<std::int32_t>((*registers)[2]);
            const std::int32_t width =
                static_cast<std::int32_t>((*registers)[3]);
            const std::int32_t height =
                static_cast<std::int32_t>((*registers)[4]);
            const std::int32_t border =
                static_cast<std::int32_t>((*registers)[5]);
            const std::uint32_t format =
                static_cast<std::uint32_t>((*registers)[6]);
            const std::uint32_t type =
                static_cast<std::uint32_t>((*registers)[7]);
            (*registers)[0] = 0;
            return TexImage2d(target, level, internal_format, width, height,
                              border, format, type,
                              registers->stack_pointer, dispatch_error);
        },
        error))
        return false;
    if (!registry->Register(
            "glCreateShader",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                std::uint64_t result = 0;
                if (!CreateShader(
                        static_cast<std::uint32_t>((*registers)[0]), &result,
                        dispatch_error)) {
                    (*registers)[0] = 0;
                    return false;
                }
                (*registers)[0] = result;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glTexSubImage2D",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t target =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::int32_t level =
                    static_cast<std::int32_t>((*registers)[1]);
                const std::int32_t x_offset =
                    static_cast<std::int32_t>((*registers)[2]);
                const std::int32_t y_offset =
                    static_cast<std::int32_t>((*registers)[3]);
                const std::int32_t width =
                    static_cast<std::int32_t>((*registers)[4]);
                const std::int32_t height =
                    static_cast<std::int32_t>((*registers)[5]);
                const std::uint32_t format =
                    static_cast<std::uint32_t>((*registers)[6]);
                const std::uint32_t type =
                    static_cast<std::uint32_t>((*registers)[7]);
            (*registers)[0] = 0;
            return TexSubImage2d(
                target, level, x_offset, y_offset, width, height,
                format, type, registers->stack_pointer, dispatch_error);
            },
            error))
        return false;
    // glTexStorage2D/3D (ES3 core; EXT aliases for pre-ES3 drivers). Unity's
    // GLES3 device resolves these via dlsym/eglGetProcAddress and allocates
    // every render-target texture through them — when the name is missing the
    // guest silently skips storage definition and later attaches an empty
    // texture, surfacing as GL_INVALID_FRAMEBUFFER_OPERATION at glClear.
    const auto tex_storage =
        [this](Aarch64ImportRegistry::Registers* registers,
               std::string* dispatch_error, bool three_dimensional) {
            constexpr std::uint32_t kGlTexture2d = 0x0de1;
            constexpr std::uint32_t kGlTextureCubeMap = 0x8513;
            constexpr std::uint32_t kGlTexture3d = 0x806f;
            constexpr std::uint32_t kGlTexture2dArray = 0x8c1a;
            const std::uint32_t target =
                static_cast<std::uint32_t>((*registers)[0]);
            const std::int32_t levels =
                static_cast<std::int32_t>((*registers)[1]);
            const std::uint32_t internal_format =
                static_cast<std::uint32_t>((*registers)[2]);
            const std::int32_t width =
                static_cast<std::int32_t>((*registers)[3]);
            const std::int32_t height =
                static_cast<std::int32_t>((*registers)[4]);
            const std::int32_t depth =
                three_dimensional
                    ? static_cast<std::int32_t>((*registers)[5])
                    : 0;
            (*registers)[0] = 0;
            const bool valid_target =
                three_dimensional
                    ? (target == kGlTexture3d || target == kGlTexture2dArray)
                    : (target == kGlTexture2d || target == kGlTextureCubeMap);
            if (!valid_target || levels < 1 || levels > 16 || width < 1 ||
                height < 1 || (three_dimensional && depth < 1) ||
                width > 16384 || height > 16384 || depth > 16384) {
                SetError(dispatch_error,
                         "native GLES glTexStorage contract is not "
                         "implemented: target=" + std::to_string(target) +
                             " levels=" + std::to_string(levels));
                return false;
            }
            if (!initialized_ || shutdown_ ||
                eglGetCurrentContext() == EGL_NO_CONTEXT) {
                SetError(dispatch_error,
                         "glTexStorage requires a context current on the "
                         "calling thread");
                return false;
            }
            std::lock_guard texture_lock(texture_mutex_);
            const std::uint32_t bound_texture =
                BoundTextureForUploadTarget(target);
            if (bound_texture == 0 ||
                !armr_texture_has_v1(texture_objects_.get(),bound_texture)) {
                SetError(dispatch_error,
                         "native GLES glTexStorage has no owned texture "
                         "bound");
                return false;
            }
            ClearGlErrors();
            if (three_dimensional)
                glTexStorage3D(static_cast<GLenum>(target),
                               static_cast<GLsizei>(levels),
                               static_cast<GLenum>(internal_format),
                               static_cast<GLsizei>(width),
                               static_cast<GLsizei>(height),
                               static_cast<GLsizei>(depth));
            else
                glTexStorage2D(static_cast<GLenum>(target),
                               static_cast<GLsizei>(levels),
                               static_cast<GLenum>(internal_format),
                               static_cast<GLsizei>(width),
                               static_cast<GLsizei>(height));
            if (!CheckGlCall(three_dimensional ? "glTexStorage3D"
                                               : "glTexStorage2D",
                             dispatch_error))
                return false;
            // Immutable storage defines every level at once; record each so
            // glTexSubImage*/FBO-attach completeness checks see real dims.
            const std::uint32_t face_base =
                target == kGlTextureCubeMap ? 0x8515u : target;
            const std::uint32_t face_count =
                target == kGlTextureCubeMap ? 6u : 1u;
            for (std::uint32_t face = 0; face < face_count; ++face) {
                for (std::int32_t level = 0; level < levels; ++level) {
                    const std::int32_t mip_w = std::max(1, width >> level);
                    const std::int32_t mip_h = std::max(1, height >> level);
                    armr_texture_levels_define_v1(texture_levels_.get(),bound_texture,
                        face_base+face,level,mip_w,mip_h);
                }
            }
            if (TraceGuestGraphics()) std::fprintf(stderr,
                         "ISOMR_TEXSTORAGE tgt=%x tex=%u levels=%d ifmt=%x "
                         "%dx%dx%d\n",
                         target, bound_texture, levels, internal_format,
                         width, height, depth);
            return true;
        };
    for (const char* name :
         {"glTexStorage2D", "glTexStorage2DEXT", "glTexStorage3D",
          "glTexStorage3DEXT"}) {
        const bool three_d = name[12] == '3';
        if (!registry->Register(
                name,
                [tex_storage, three_d](
                    Aarch64ImportRegistry::Registers* registers,
                    std::string* dispatch_error) {
                    return tex_storage(registers, dispatch_error, three_d);
                },
                error))
            return false;
    }
    if (!registry->Register(
            "glShaderSource",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t shader =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::int32_t count =
                    static_cast<std::int32_t>((*registers)[1]);
                const std::uint64_t strings = (*registers)[2];
                const std::uint64_t lengths = (*registers)[3];
                (*registers)[0] = 0;
                return ShaderSource(shader, count, strings, lengths,
                                    dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glCompileShader",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t shader =
                    static_cast<std::uint32_t>((*registers)[0]);
                (*registers)[0] = 0;
                return CompileShader(shader, dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glGetShaderiv",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t shader =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::uint32_t name =
                    static_cast<std::uint32_t>((*registers)[1]);
                const std::uint64_t output = (*registers)[2];
                (*registers)[0] = 0;
                return GetShaderInteger(shader, name, output,
                                        dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glGetShaderInfoLog",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t shader =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::int32_t buffer_size =
                    static_cast<std::int32_t>((*registers)[1]);
                const std::uint64_t output_length = (*registers)[2];
                const std::uint64_t output_log = (*registers)[3];
                (*registers)[0] = 0;
                return GetShaderText(ShaderText::CompilerLog, shader, buffer_size, output_length,
                                        output_log, dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glDeleteShader",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t shader =
                    static_cast<std::uint32_t>((*registers)[0]);
                (*registers)[0] = 0;
                return DeleteShader(shader, dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "eglGetProcAddress",
            [this, registry](Aarch64ImportRegistry::Registers* registers,
                             std::string* dispatch_error) {
                std::uint64_t result = 0;
                if (!GetProcAddress(registry, (*registers)[0], &result,
                                    dispatch_error)) {
                    (*registers)[0] = 0;
                    return false;
                }
                (*registers)[0] = result;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glCreateProgram",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                std::uint64_t result = 0;
                if (!CreateProgram(&result, dispatch_error)) {
                    (*registers)[0] = 0;
                    return false;
                }
                (*registers)[0] = result;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glAttachShader",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t program =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::uint32_t shader =
                    static_cast<std::uint32_t>((*registers)[1]);
                (*registers)[0] = 0;
                return AttachShader(program, shader, dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glBindAttribLocation",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t program =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::uint32_t index =
                    static_cast<std::uint32_t>((*registers)[1]);
                const std::uint64_t name = (*registers)[2];
                (*registers)[0] = 0;
                return BindAttribLocation(program, index, name,
                                          dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glLinkProgram",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t program =
                    static_cast<std::uint32_t>((*registers)[0]);
                (*registers)[0] = 0;
                return LinkProgram(program, dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glGetProgramiv",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t program =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::uint32_t name =
                    static_cast<std::uint32_t>((*registers)[1]);
                const std::uint64_t output = (*registers)[2];
                (*registers)[0] = 0;
                return GetProgramInteger(program, name, output,
                                         dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glGetProgramInfoLog",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t program =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::int32_t buffer_size =
                    static_cast<std::int32_t>((*registers)[1]);
                const std::uint64_t output_length = (*registers)[2];
                const std::uint64_t output_log = (*registers)[3];
                (*registers)[0] = 0;
                return GetShaderText(ShaderText::LinkerLog, program, buffer_size,
                                         output_length, output_log,
                                         dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glGetUniformLocation",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                std::uint64_t result = 0;
                if (!GetVariableLocation(
                        true, static_cast<std::uint32_t>((*registers)[0]),
                        (*registers)[1], &result, dispatch_error)) {
                    (*registers)[0] = 0;
                    return false;
                }
                (*registers)[0] = result;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glGetAttribLocation",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                std::uint64_t result = 0;
                if (!GetVariableLocation(
                        false, static_cast<std::uint32_t>((*registers)[0]),
                        (*registers)[1], &result, dispatch_error)) {
                    (*registers)[0] = 0;
                    return false;
                }
                (*registers)[0] = result;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glUseProgram",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t program =
                    static_cast<std::uint32_t>((*registers)[0]);
                (*registers)[0] = 0;
                return UseProgram(program, dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glDrawElements",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t mode =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::int32_t count =
                    static_cast<std::int32_t>((*registers)[1]);
                const std::uint32_t type =
                    static_cast<std::uint32_t>((*registers)[2]);
                const std::uint64_t indices = (*registers)[3];
                (*registers)[0] = 0;
                return DrawElements(mode, count, type, indices,
                                    dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glDeleteProgram",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t program =
                    static_cast<std::uint32_t>((*registers)[0]);
                (*registers)[0] = 0;
                return DeleteProgram(program, dispatch_error);
            },
            error))
        return false;
    if (!RegisterDeferredGlesImports(registry, error)) return false;
    if (!RegisterGuestSurfaceImports(registry, error)) return false;
    // Android EGL installs a no-context dispatch table after a guest unbinds.
    // These specific void cleanup calls must touch neither guest memory nor
    // another thread's GL resources. In particular an attachment query leaves
    // the caller's output unchanged; no imaginary framebuffer is reported.
    for (const auto* name : {"glDeleteTextures","glBindBuffer","glDeleteBuffers",
             "glBindVertexArray","glBindVertexArrayOES","glBindVertexArrayEXT",
             "glDeleteVertexArrays","glDeleteVertexArraysOES","glDeleteVertexArraysEXT",
             "glDisableVertexAttribArray","glUseProgram","glDetachShader",
             "glDeleteShader","glDeleteProgram","glBindFramebuffer",
             "glBindRenderbuffer","glDeleteFramebuffers","glDeleteRenderbuffers",
             "glGetFramebufferAttachmentParameteriv"}) {
        if (!registry->DecorateCallable(name, [](Aarch64ImportRegistry::Handler real) {
            return [real=std::move(real)](Aarch64ImportRegistry::Registers* r,std::string* err) {
                if (g_guest_explicitly_unbound && eglGetCurrentContext()==EGL_NO_CONTEXT) {
                    if (!g_reported_no_context_cleanup) {
                        g_reported_no_context_cleanup=true;
                        std::fprintf(stderr,"ARMR_GLES no-current-context: ignored void cleanup on released guest thread\n");
                    }
                    return true; // void; do not read or mutate any resource
                }
                return real(r,err);
            };
        },error)) return false;
    }
    return true;
}

// GLES1-era entry points the PvZ renderer links against that the core
// registration above does not cover. Each forwards to the owned ANGLE
// context; guest pointers are translated through the guest address space.
bool NativeGles::RegisterDeferredGlesImports(Aarch64ImportRegistry* registry,
                                             std::string* error) {
    using Registers = Aarch64ImportRegistry::Registers;
    if (registry == nullptr) {
        SetError(error, "native GLES import registry is unavailable");
        return false;
    }
    const auto gate = [this](const char* name, std::string* dispatch_error) {
        // PvZ creates and binds its own ANGLE context through the egl*
        // imports; this layer's internal context is not involved. Host GL
        // calls route through ANGLE's per-thread current context, so only
        // require that one exists.
        if (shutdown_ || eglGetCurrentContext() == EGL_NO_CONTEXT) {
            SetError(dispatch_error,
                     std::string(name) +
                         " requires a context current on the calling thread");
            return false;
        }
        HarvestGuestGlErrors();
        return true;
    };
    static_assert(sizeof(GLfloat) == 4 && sizeof(GLint) == 4 &&
                  sizeof(GLuint) == 4);
    // Rust owns the guest names, integer/float lane shapes, bool width and
    // argument decoding. Only concrete GLES entry points stay at the driver.
    for (std::uint32_t op=0; op<armr_raster_count_v1(); ++op) {
        const char* name=armr_raster_name_v1(op);
        if(!name || !registry->Register(name,[this,gate,name,op](Aarch64ImportRegistry::Registers* r,std::string* error) {
            if(!gate(name,error))return false;
            const auto issue=[](std::uint32_t op,const std::uint32_t* v) noexcept -> std::uint32_t {
                switch(op) {
                    case ARMR_RASTER_CLEAR: glClear(v[0]); break;
                    case ARMR_RASTER_LINEWIDTH: glLineWidth(std::bit_cast<GLfloat>(v[0])); break;
                    case ARMR_RASTER_POLYGONOFFSET: glPolygonOffset(std::bit_cast<GLfloat>(v[0]), std::bit_cast<GLfloat>(v[1])); break;
                    case ARMR_RASTER_SAMPLECOVERAGE: glSampleCoverage(std::bit_cast<GLfloat>(v[0]), static_cast<GLboolean>(v[1])); break;
                    case ARMR_RASTER_SCISSOR: glScissor(std::bit_cast<GLint>(v[0]), std::bit_cast<GLint>(v[1]), std::bit_cast<GLint>(v[2]), std::bit_cast<GLint>(v[3])); break;
                    case ARMR_RASTER_VIEWPORT: glViewport(std::bit_cast<GLint>(v[0]), std::bit_cast<GLint>(v[1]), std::bit_cast<GLint>(v[2]), std::bit_cast<GLint>(v[3])); break;
                    case ARMR_RASTER_BLENDCOLOR: glBlendColor(std::bit_cast<GLfloat>(v[0]), std::bit_cast<GLfloat>(v[1]), std::bit_cast<GLfloat>(v[2]), std::bit_cast<GLfloat>(v[3])); break;
                    case ARMR_RASTER_BLENDEQUATION: glBlendEquation(v[0]); break;
                    case ARMR_RASTER_BLENDEQUATIONSEPARATE: glBlendEquationSeparate(v[0], v[1]); break;
                    case ARMR_RASTER_BLENDFUNC: glBlendFunc(v[0], v[1]); break;
                    case ARMR_RASTER_BLENDFUNCSEPARATE: glBlendFuncSeparate(v[0], v[1], v[2], v[3]); break;
                    case ARMR_RASTER_CLEARCOLOR: glClearColor(std::bit_cast<GLfloat>(v[0]), std::bit_cast<GLfloat>(v[1]), std::bit_cast<GLfloat>(v[2]), std::bit_cast<GLfloat>(v[3])); break;
                    case ARMR_RASTER_CLEARDEPTHF: glClearDepthf(std::bit_cast<GLfloat>(v[0])); break;
                    case ARMR_RASTER_CLEARSTENCIL: glClearStencil(std::bit_cast<GLint>(v[0])); break;
                    case ARMR_RASTER_COLORMASK: glColorMask(static_cast<GLboolean>(v[0]), static_cast<GLboolean>(v[1]), static_cast<GLboolean>(v[2]), static_cast<GLboolean>(v[3])); break;
                    case ARMR_RASTER_CULLFACE: glCullFace(v[0]); break;
                    case ARMR_RASTER_DEPTHFUNC: glDepthFunc(v[0]); break;
                    case ARMR_RASTER_DEPTHMASK: glDepthMask(static_cast<GLboolean>(v[0])); break;
                    case ARMR_RASTER_DEPTHRANGEF: glDepthRangef(std::bit_cast<GLfloat>(v[0]), std::bit_cast<GLfloat>(v[1])); break;
                    case ARMR_RASTER_FRONTFACE: glFrontFace(v[0]); break;
                    case ARMR_RASTER_STENCILFUNC: glStencilFunc(v[0], std::bit_cast<GLint>(v[1]), v[2]); break;
                    case ARMR_RASTER_STENCILFUNCSEPARATE: glStencilFuncSeparate(v[0], v[1], std::bit_cast<GLint>(v[2]), v[3]); break;
                    case ARMR_RASTER_STENCILMASK: glStencilMask(v[0]); break;
                    case ARMR_RASTER_STENCILMASKSEPARATE: glStencilMaskSeparate(v[0], v[1]); break;
                    case ARMR_RASTER_STENCILOP: glStencilOp(v[0], v[1], v[2]); break;
                    case ARMR_RASTER_STENCILOPSEPARATE: glStencilOpSeparate(v[0], v[1], v[2], v[3]); break;
                    default: return GL_INVALID_OPERATION;
                }
                return glGetError();
            };
            // The fixed four SDL/ANGLE uniforms and enums use only the
            // low AArch64 lane. No ambient FPU conversion or pointer reads.
            std::uint32_t lanes[4]; for(std::size_t i=0;i<4;i++)lanes[i]=static_cast<std::uint32_t>(r->vector[i][0]);
            const auto status=armr_raster_apply_v1(op,r->general.data(),lanes,issue);
            (*r)[0]=0; LatchGuestGlError(status);
            return true; // ordinary GL errors are guest-visible, not fatal
        },error))return false;
    }
    // Rust owns the complete GLES uniform setter registry and its AAPCS64
    // decode. Only the synchronous, correctly typed GLES call stays here;
    // scalar forms use the equivalent count-one vector form.
    for (std::uint32_t op = 0; const char* name = armr_uniform_name_v1(op); ++op) {
        if (!registry->Register(
                name,
                [this, gate, op, name](Aarch64ImportRegistry::Registers* r,
                                      std::string* dispatch_error) {
                    ArmrGlesUniformArgsV1 args{};
                    for (std::size_t i = 0; i < 5; ++i) args.x[i] = (*r)[i];
                    for (std::size_t i = 0; i < 4; ++i)
                        std::memcpy(&args.s[i], r->vector[i].data(), sizeof(args.s[i]));
                    (*r)[0] = 0;
                    if (!gate(name, dispatch_error)) return false;
                    const auto drive = [](void*, std::uint32_t kind, std::uint32_t cols,
                                          std::uint32_t rows, std::int32_t loc,
                                          std::int32_t count, std::uint32_t trans,
                                          const void* values) noexcept -> std::uint32_t {
                        if (kind == ARMR_UNIFORM_FLOAT) {
                            using Fn = void (APIENTRY *)(GLint, GLsizei, const GLfloat*);
                            const Fn functions[] = {glUniform1fv, glUniform2fv, glUniform3fv, glUniform4fv};
                            functions[cols-1](loc, count, static_cast<const GLfloat*>(values));
                        } else if (kind == ARMR_UNIFORM_INT) {
                            using Fn = void (APIENTRY *)(GLint, GLsizei, const GLint*);
                            const Fn functions[] = {glUniform1iv, glUniform2iv, glUniform3iv, glUniform4iv};
                            functions[cols-1](loc, count, static_cast<const GLint*>(values));
                        } else if (kind == ARMR_UNIFORM_UINT) {
                            using Fn = void (APIENTRY *)(GLint, GLsizei, const GLuint*);
                            const Fn functions[] = {glUniform1uiv, glUniform2uiv, glUniform3uiv, glUniform4uiv};
                            functions[cols-1](loc, count, static_cast<const GLuint*>(values));
                        } else {
                            using Fn = void (APIENTRY *)(GLint, GLsizei, GLboolean, const GLfloat*);
                            const Fn square[] = {glUniformMatrix2fv, glUniformMatrix3fv, glUniformMatrix4fv};
                            Fn fn = nullptr;
                            if (cols == rows) {
                                fn = square[cols-2];
                            } else {
                                // The API signatures and calling convention
                                // are identical for all six rectangular forms.
                                const char* rectangular[3][3] = {
                                    {nullptr, "glUniformMatrix2x3fv", "glUniformMatrix2x4fv"},
                                    {"glUniformMatrix3x2fv", nullptr, "glUniformMatrix3x4fv"},
                                    {"glUniformMatrix4x2fv", "glUniformMatrix4x3fv", nullptr}};
                                fn = reinterpret_cast<Fn>(eglGetProcAddress(rectangular[cols-2][rows-2]));
                            }
                            if (!fn) return GL_INVALID_OPERATION;
                            fn(loc, count, static_cast<GLboolean>(trans), static_cast<const GLfloat*>(values));
                        }
                        return glGetError();
                    };
                    const auto read = [](void* ctx, std::uint64_t address,
                                         void* out, std::size_t bytes) noexcept -> std::uint32_t {
                        // This preflight is only necessary before a guest
                        // array access. Scalar and no-op setters go straight
                        // to the driver, with no extra GL state query.
                        GLint active = 0;
                        glGetIntegerv(GL_CURRENT_PROGRAM, &active);
                        const auto query_error = glGetError();
                        if (query_error != GL_NO_ERROR) return query_error;
                        if (active == 0 && !PipelineProgram(0x8259 /* GL_ACTIVE_PROGRAM */))
                            return GL_INVALID_OPERATION;
                        if (address == 0 ||
                            address > UINT64_MAX - (bytes-1))
                            return ARMR_UNIFORM_BAD_MEMORY;
                        try {
                            return static_cast<GuestAddressSpace*>(ctx)->Read(address, out, bytes)
                                ? 0 : ARMR_UNIFORM_BAD_MEMORY;
                        } catch (...) { return ARMR_UNIFORM_BAD_MEMORY; }
                    };
                    const auto status = armr_uniform_dispatch_v1(op, &args, memory_, drive, read);
                    if (status == ARMR_UNIFORM_BAD_MEMORY) {
                        SetError(dispatch_error, std::string(name) + " guest values are invalid");
                        return false;
                    }
                    LatchGuestGlError(status);
                    return true;
                }, error)) return false;
    }
    // The reflection callback is deliberately typed and performs *only*
    // host driver operations. Rust enumerates active names/array elements
    // and publishes the exact returned component count to guest memory.
    const ArmrUniformQueryFn uniform_query_driver =
        [](void*, std::uint32_t op, std::uint32_t program, std::uint32_t a,
           std::uint32_t b, void* data, std::size_t capacity,
           ArmrUniformMetaV1* meta) noexcept -> std::uint32_t {
            switch (op) {
                case 0: glGetProgramiv(program, a, static_cast<GLint*>(data)); break;
                case 1:
                    glGetActiveUniform(program,a,static_cast<GLsizei>(capacity),
                        &meta->length,&meta->count,&meta->type,static_cast<GLchar*>(data));
                    break;
                case 8:
                    glGetActiveAttrib(program,a,static_cast<GLsizei>(capacity),
                        &meta->length,&meta->count,&meta->type,static_cast<GLchar*>(data));
                    break;
                case 2: meta->count=glGetUniformLocation(program,static_cast<const GLchar*>(data)); break;
                case 3: glGetUniformfv(program,static_cast<GLint>(a),static_cast<GLfloat*>(data)); break;
                case 4: glGetUniformiv(program,static_cast<GLint>(a),static_cast<GLint*>(data)); break;
                case 5: glGetUniformuiv(program,static_cast<GLint>(a),static_cast<GLuint*>(data)); break;
                case 6: glGetActiveUniformBlockiv(program,a,b,static_cast<GLint*>(data)); break;
                case 7:
                    glGetActiveUniformBlockName(program,a,static_cast<GLsizei>(capacity),
                        &meta->length,static_cast<GLchar*>(data));
                    break;
                default: return GL_INVALID_ENUM;
            }
            return glGetError();
        };
    const ArmrUniformWriteFn uniform_query_write =
        [](void* ctx, std::uint64_t address, const void* data,
           std::size_t bytes) noexcept -> std::int32_t {
            auto* memory=static_cast<GuestAddressSpace*>(ctx);
            try {
                return data ? memory->Write(address,data,bytes)
                            : memory->IsWritableRange(address,bytes);
            } catch (...) { return 0; }
        };
    for (std::uint32_t op=0; const char* name=armr_program_uniform_name_v1(op); ++op) {
        if (!registry->Register(name,
            [this,gate,op,name](Registers* r,std::string* dispatch_error) {
                ArmrGlesProgramUniformArgsV1 args{};
                for (std::size_t i=0;i<6;++i) args.x[i]=(*r)[i];
                for (std::size_t i=0;i<4;++i)
                    std::memcpy(&args.s[i],r->vector[i].data(),sizeof(args.s[i]));
                (*r)[0]=0;
                if (!gate(name,dispatch_error)) return false;
                if (!HasGles31() || !eglGetProcAddress(name)) {
                    LatchInvalidOperationError();return true;
                }
                const auto program=static_cast<GLuint>(args.x[0]);
                if (!program || !OwnsProgram(program)) {
                    LatchInvalidValueError();return true;
                }
                const auto drive=[](void*,std::uint32_t program,std::uint32_t kind,
                      std::uint32_t cols,std::uint32_t rows,GLint loc,GLsizei count,
                      std::uint32_t trans,const void* values) noexcept -> std::uint32_t {
                    constexpr const char* vector_names[3][4]={
                        {"glProgramUniform1fv","glProgramUniform2fv","glProgramUniform3fv","glProgramUniform4fv"},
                        {"glProgramUniform1iv","glProgramUniform2iv","glProgramUniform3iv","glProgramUniform4iv"},
                        {"glProgramUniform1uiv","glProgramUniform2uiv","glProgramUniform3uiv","glProgramUniform4uiv"}};
                    if (kind<3) {
                        const auto proc=eglGetProcAddress(vector_names[kind][cols-1]);
                        if (!proc) return GL_INVALID_OPERATION;
                        if (kind==ARMR_UNIFORM_FLOAT) {
                            using Fn=void(APIENTRY*)(GLuint,GLint,GLsizei,const GLfloat*);
                            reinterpret_cast<Fn>(proc)(program,loc,count,static_cast<const GLfloat*>(values));
                        } else if (kind==ARMR_UNIFORM_INT) {
                            using Fn=void(APIENTRY*)(GLuint,GLint,GLsizei,const GLint*);
                            reinterpret_cast<Fn>(proc)(program,loc,count,static_cast<const GLint*>(values));
                        } else {
                            using Fn=void(APIENTRY*)(GLuint,GLint,GLsizei,const GLuint*);
                            reinterpret_cast<Fn>(proc)(program,loc,count,static_cast<const GLuint*>(values));
                        }
                    } else {
                        constexpr const char* matrices[3][3]={
                          {"glProgramUniformMatrix2fv","glProgramUniformMatrix2x3fv","glProgramUniformMatrix2x4fv"},
                          {"glProgramUniformMatrix3x2fv","glProgramUniformMatrix3fv","glProgramUniformMatrix3x4fv"},
                          {"glProgramUniformMatrix4x2fv","glProgramUniformMatrix4x3fv","glProgramUniformMatrix4fv"}};
                        using Fn=void(APIENTRY*)(GLuint,GLint,GLsizei,GLboolean,const GLfloat*);
                        auto fn=reinterpret_cast<Fn>(eglGetProcAddress(matrices[cols-2][rows-2]));
                        if (!fn) return GL_INVALID_OPERATION;
                        fn(program,loc,count,static_cast<GLboolean>(trans),static_cast<const GLfloat*>(values));
                    }
                    return glGetError();
                };
                const auto read=[](void* context,std::uint64_t address,void* out,std::size_t bytes)
                        noexcept -> std::uint32_t {
                    if (!address) return ARMR_UNIFORM_BAD_MEMORY;
                    try{return static_cast<GuestAddressSpace*>(context)->Read(address,out,bytes)
                        ? 0 : ARMR_UNIFORM_BAD_MEMORY;}catch(...){return ARMR_UNIFORM_BAD_MEMORY;}
                };
                const auto status=armr_program_uniform_dispatch_v1(op,&args,memory_,drive,read);
                if (status==ARMR_UNIFORM_BAD_MEMORY) {
                    SetError(dispatch_error,std::string(name)+" guest values unreadable");return false;
                }
                LatchGuestGlError(status); return true;
            },error)) return false;
    }
    struct PipelineContext { NativeGles* owner; GuestAddressSpace* memory; };
    const ArmrPipelineDriver pipeline_driver=[](void* ctx,std::uint32_t op,
                            const ArmrPipelineDriverCall* c) noexcept -> std::uint32_t {
        auto* self=static_cast<PipelineContext*>(ctx)->owner;
        const auto& a=c->args;
        auto proc=eglGetProcAddress(armr_pipeline_name_v1(op));
        if (!proc) return GL_INVALID_OPERATION;
        switch(op) {
            case ARMR_PIPELINE_GEN:{
                using Fn=void(APIENTRY*)(GLsizei,GLuint*);
                reinterpret_cast<Fn>(proc)(static_cast<GLsizei>(a[0]),static_cast<GLuint*>(c->output));break;
            }
            case ARMR_PIPELINE_DELETE:{
                using Fn=void(APIENTRY*)(GLsizei,const GLuint*);
                reinterpret_cast<Fn>(proc)(static_cast<GLsizei>(a[0]),static_cast<const GLuint*>(c->input));break;
            }
            case ARMR_PIPELINE_IS:{
                using Fn=GLboolean(APIENTRY*)(GLuint);
                *c->result=reinterpret_cast<Fn>(proc)(static_cast<GLuint>(a[0]));break;
            }
            case ARMR_PIPELINE_BIND:case ARMR_PIPELINE_VALIDATE:{
                using Fn=void(APIENTRY*)(GLuint);
                reinterpret_cast<Fn>(proc)(static_cast<GLuint>(a[0]));break;
            }
            case ARMR_PIPELINE_STAGES:{
                using Fn=void(APIENTRY*)(GLuint,GLbitfield,GLuint);
                reinterpret_cast<Fn>(proc)(static_cast<GLuint>(a[0]),static_cast<GLbitfield>(a[1]),static_cast<GLuint>(a[2]));break;
            }
            case ARMR_PIPELINE_ACTIVE:{
                using Fn=void(APIENTRY*)(GLuint,GLuint);
                reinterpret_cast<Fn>(proc)(static_cast<GLuint>(a[0]),static_cast<GLuint>(a[1]));break;
            }
            case ARMR_PIPELINE_GET:{
                using Fn=void(APIENTRY*)(GLuint,GLenum,GLint*);
                reinterpret_cast<Fn>(proc)(static_cast<GLuint>(a[0]),static_cast<GLenum>(a[1]),static_cast<GLint*>(c->output));break;
            }
            case ARMR_PIPELINE_LOG:{
                using Fn=void(APIENTRY*)(GLuint,GLsizei,GLsizei*,GLchar*);
                reinterpret_cast<Fn>(proc)(static_cast<GLuint>(a[0]),static_cast<GLsizei>(a[1]),
                    c->written,static_cast<GLchar*>(c->output));break;
            }
            case ARMR_PIPELINE_CREATE:{
                using Fn=GLuint(APIENTRY*)(GLenum,GLsizei,const GLchar* const*);
                const auto program=reinterpret_cast<Fn>(proc)(static_cast<GLenum>(a[0]),
                    static_cast<GLsizei>(a[1]),static_cast<const GLchar* const*>(c->input));
                const auto status=glGetError();
                if (status!=GL_NO_ERROR) {
                    if (program)glDeleteProgram(program);
                    return status;
                }
                if (!program) return GL_NO_ERROR;
                try {
                    std::lock_guard lock(self->shader_objects_mutex_);
                    if (!armr_shader_objects_register_v1(self->shader_objects_.get(),ARMR_PROGRAM_OBJECT,program)) {
                        glDeleteProgram(program);return GL_OUT_OF_MEMORY;
                    }
                } catch(...) { glDeleteProgram(program); return GL_OUT_OF_MEMORY; }
                *c->result=program;return GL_NO_ERROR;
            }
            default:return GL_INVALID_ENUM;
        }
        return glGetError();
    };
    const ArmrPipelineRead pipeline_read=[](void* ctx,std::uint64_t a,void* d,std::size_t n) noexcept -> std::int32_t {
        try{return static_cast<PipelineContext*>(ctx)->memory->Read(a,d,n);}catch(...){return 0;}
    };
    const ArmrPipelineWrite pipeline_write=[](void* ctx,std::uint64_t a,const void* d,std::size_t n) noexcept -> std::int32_t {
        auto* memory=static_cast<PipelineContext*>(ctx)->memory;
        try{return d?memory->Write(a,d,n):memory->IsWritableRange(a,n);}catch(...){return 0;}
    };
    const ArmrPipelineLength pipeline_length=[](void* ctx,std::uint64_t a,std::size_t max,std::size_t* n) noexcept -> std::int32_t {
        try{
            std::uint64_t length=0;std::string error;
            if (!static_cast<PipelineContext*>(ctx)->memory->BoundedStringLength(a,max,&length,&error))return 0;
            *n=static_cast<std::size_t>(length);return 1;
        }catch(...){return 0;}
    };
    for (std::uint32_t op=0;const char* name=armr_pipeline_name_v1(op);++op) {
        if (!registry->Register(name,
            [this,gate,op,name,pipeline_driver,pipeline_read,pipeline_write,pipeline_length](
                Registers* r,std::string* dispatch_error) {
                std::array<std::uint64_t,8> args{};
                std::copy_n(r->general.begin(),args.size(),args.begin());(*r)[0]=0;
                if (!gate(name,dispatch_error)) return false;
                if (!HasGles31() || !eglGetProcAddress(name)) {
                    LatchInvalidOperationError();return true;
                }
                if (op==ARMR_PIPELINE_STAGES || op==ARMR_PIPELINE_ACTIVE) {
                    const auto program=static_cast<GLuint>(args[op==ARMR_PIPELINE_STAGES?2:1]);
                    if (program&&!OwnsProgram(program)) {LatchInvalidValueError();return true;}
                }
                (void)CurrentVertexContext();
                PipelineContext context{this,memory_};
                std::uint64_t result=0;std::uint32_t status=0;
                {
                    std::lock_guard lock(pipeline_mutex_);
                    status=armr_pipeline_dispatch_v1(pipeline_names_.get(),FramebufferScope(eglGetCurrentContext()),
                        op,args.data(),&result,&context,pipeline_driver,pipeline_read,pipeline_write,pipeline_length);
                }
                if (status==ARMR_PIPELINE_BAD_MEMORY) {
                    SetError(dispatch_error,std::string(name)+" guest pipeline memory invalid");return false;
                }
                LatchGuestGlError(status);(*r)[0]=result;
                if (status==0 && (op==ARMR_PIPELINE_DELETE||op==ARMR_PIPELINE_STAGES||op==ARMR_PIPELINE_ACTIVE)) {
                    std::lock_guard lock(shader_objects_mutex_);
                    SweepShaderObjectsLocked(ARMR_PROGRAM_OBJECT);
                }
                return true;
            },error)) return false;
    }
    const auto uniform_status = [this](const char* name, std::uint32_t status,
                                       std::string* dispatch_error) {
        if (status==ARMR_UNIFORM_BAD_MEMORY) {
            SetError(dispatch_error,std::string(name)+" output is unwritable");
            return false;
        }
        LatchGuestGlError(status);
        return true;
    };
    const char* query_names[]={"glGetUniformfv","glGetUniformiv","glGetUniformuiv"};
    for (std::uint32_t kind=0;kind<3;++kind) {
        const char* name=query_names[kind];
        if (!registry->Register(name,
                [this,gate,kind,name,uniform_query_driver,uniform_query_write,uniform_status](
                    Aarch64ImportRegistry::Registers* r,std::string* dispatch_error) {
                    const auto program=static_cast<GLuint>((*r)[0]);
                    const auto loc=static_cast<GLint>((*r)[1]);
                    const auto out=(*r)[2];(*r)[0]=0;
                    if (!gate(name,dispatch_error)) return false;
                    return uniform_status(name,armr_uniform_query_v1(kind,program,loc,out,memory_,
                        uniform_query_driver,uniform_query_write),dispatch_error);
                },error)) return false;
    }
    for (std::uint32_t kind=0;kind<3;++kind) {
        const bool block=kind==1;
        const char* name=block?"glGetActiveUniformBlockName":kind==2?"glGetActiveAttrib":"glGetActiveUniform";
        if (!registry->Register(name,
                [this,gate,kind,block,name,uniform_query_driver,uniform_query_write,uniform_status](
                    Aarch64ImportRegistry::Registers* r,std::string* dispatch_error) {
                    const auto program=static_cast<GLuint>((*r)[0]);
                    const auto index=static_cast<GLuint>((*r)[1]);
                    const auto cap=static_cast<GLsizei>((*r)[2]);
                    const std::uint64_t out[]{(*r)[3],block?0:(*r)[4],block?0:(*r)[5],
                                              (*r)[block?4:6]};
                    (*r)[0]=0;
                    if (!gate(name,dispatch_error)) return false;
                    if (block && !HasGlesCoreMinor('0')) {LatchInvalidOperationError();return true;}
                    if (!OwnsProgram(program)) {
                        LatchGuestGlError(OwnsShader(program)?GL_INVALID_OPERATION:GL_INVALID_VALUE);return true;
                    }
                    return uniform_status(name,armr_uniform_active_v1(kind,program,index,cap,out,
                        memory_,uniform_query_driver,uniform_query_write),dispatch_error);
                },error)) return false;
    }
    if (!registry->Register("glGetActiveUniformBlockiv",
            [this,gate,uniform_query_driver,uniform_query_write,uniform_status](
                Aarch64ImportRegistry::Registers* r,std::string* dispatch_error) {
                const auto program=static_cast<GLuint>((*r)[0]);
                const auto index=static_cast<GLuint>((*r)[1]);
                const auto pname=static_cast<GLenum>((*r)[2]);
                const auto out=(*r)[3];(*r)[0]=0;
                constexpr const char* name="glGetActiveUniformBlockiv";
                if (!gate(name,dispatch_error)) return false;
                return uniform_status(name,armr_uniform_blockiv_v1(program,index,pname,out,memory_,
                    uniform_query_driver,uniform_query_write),dispatch_error);
            },error)) return false;
    const ArmrStateQueryFn state_query_driver =
        [](void*, std::uint32_t kind, std::uint32_t pname, std::uint32_t index,
           void* values, std::size_t) noexcept -> std::uint32_t {
            if(kind<4 && WindowDefault() && (pname==GL_FRAMEBUFFER_BINDING||pname==0x8caa||pname==0x0c02||pname==0x8825)){
              GLint logical=0;glGetIntegerv(pname,&logical);
              if((pname==GL_FRAMEBUFFER_BINDING||pname==0x8caa) && static_cast<GLuint>(logical)==WindowDefault())logical=0;
              if((pname==0x0c02||pname==0x8825) && logical==GL_COLOR_ATTACHMENT0 && LogicalWindowBound(pname==0x0c02?0x8ca8:0x8ca9))logical=GL_BACK;
              if(kind==ARMR_GL_STATE_BOOL)*static_cast<GLboolean*>(values)=logical!=0;
              if(kind==ARMR_GL_STATE_FLOAT)*static_cast<GLfloat*>(values)=static_cast<float>(logical);
              if(kind==ARMR_GL_STATE_INT)*static_cast<GLint*>(values)=logical;
              if(kind==ARMR_GL_STATE_INT64)*static_cast<GLint64*>(values)=logical;
              return glGetError();
            }
            switch (kind) {
                case ARMR_GL_STATE_BOOL: glGetBooleanv(pname,static_cast<GLboolean*>(values)); break;
                case ARMR_GL_STATE_FLOAT: glGetFloatv(pname,static_cast<GLfloat*>(values)); break;
                case ARMR_GL_STATE_INT: glGetIntegerv(pname,static_cast<GLint*>(values)); break;
                case ARMR_GL_STATE_INT64: glGetInteger64v(pname,static_cast<GLint64*>(values)); break;
                case ARMR_GL_STATE_INT_INDEX: glGetIntegeri_v(pname,index,static_cast<GLint*>(values)); break;
                case ARMR_GL_STATE_INT64_INDEX: glGetInteger64i_v(pname,index,static_cast<GLint64*>(values)); break;
                case ARMR_GL_STATE_BOOL_INDEX: {
                    using BoolIndexed = void (APIENTRY *)(GLenum,GLuint,GLboolean*);
                    const auto get = reinterpret_cast<BoolIndexed>(eglGetProcAddress("glGetBooleani_v"));
                    if (!get) return GL_INVALID_OPERATION;
                    get(pname,index,static_cast<GLboolean*>(values));
                    break;
                }
                default: return GL_INVALID_ENUM;
            }
            return glGetError();
        };
    const ArmrStateWriteFn state_write =
        [](void* ctx,std::uint64_t address,const void* data,std::size_t bytes) noexcept -> std::int32_t {
            try {
                return static_cast<GuestAddressSpace*>(ctx)->Write(address,data,bytes);
            } catch (...) { return 0; }
        };
    const char* state_names[] = {"glGetBooleanv","glGetFloatv","glGetIntegerv","glGetInteger64v",
                                 "glGetIntegeri_v","glGetInteger64i_v","glGetBooleani_v"};
    for (std::uint32_t kind=0;kind<7;++kind) {
        const char* name=state_names[kind];
        if (!registry->Register(name,
                [this,gate,kind,name,state_query_driver,state_write](
                    Aarch64ImportRegistry::Registers* r,std::string* dispatch_error) {
                    const auto pname=static_cast<GLenum>((*r)[0]);
                    const auto index=kind>=4?static_cast<GLuint>((*r)[1]):0;
                    const auto out=(*r)[kind>=4?2:1];
                    (*r)[0]=0;
                    if (!gate(name,dispatch_error)) return false;
                    const auto status=armr_state_query_v1(kind,pname,index,out,memory_,
                                                         state_query_driver,state_write);
                    if (status==ARMR_GL_STATE_BAD_MEMORY) {
                        SetError(dispatch_error,std::string(name)+" guest output is invalid");
                        return false;
                    }
                    LatchGuestGlError(status);
                    return true;
                },error)) return false;
    }
    const ArmrStateQueryFn attrib_driver =
        [](void*,std::uint32_t kind,std::uint32_t pname,std::uint32_t index,
           void* values,std::size_t) noexcept -> std::uint32_t {
            switch(kind) {
                case 0: glGetVertexAttribfv(index,pname,static_cast<GLfloat*>(values)); break;
                case 1: glGetVertexAttribiv(index,pname,static_cast<GLint*>(values)); break;
                case 2: glGetVertexAttribIiv(index,pname,static_cast<GLint*>(values)); break;
                case 3: glGetVertexAttribIuiv(index,pname,static_cast<GLuint*>(values)); break;
                default: return GL_INVALID_ENUM;
            }
            return glGetError();
        };
    const char* attrib_names[]={"glGetVertexAttribfv","glGetVertexAttribiv",
                                "glGetVertexAttribIiv","glGetVertexAttribIuiv"};
    for(std::uint32_t kind=0;kind<4;++kind) {
        const char* name=attrib_names[kind];
        if(!registry->Register(name,
                [this,gate,kind,name,attrib_driver,state_write](
                    Aarch64ImportRegistry::Registers* r,std::string* dispatch_error) {
                    const auto index=static_cast<GLuint>((*r)[0]);
                    const auto pname=static_cast<GLenum>((*r)[1]);
                    const auto output=(*r)[2];(*r)[0]=0;
                    if(!gate(name,dispatch_error))return false;
                    const auto status=armr_attrib_query_v1(kind,pname,index,output,memory_,
                                                          attrib_driver,state_write);
                    if(status==ARMR_GL_STATE_BAD_MEMORY) {
                        SetError(dispatch_error,std::string(name)+" output is unwritable");
                        return false;
                    }
                    LatchGuestGlError(status);
                    return true;
                },error))return false;
    }
    const ArmrQueryDriverFn query_driver =
        [](void*,std::uint32_t op,std::uint32_t a,std::uint32_t b,
           void* data,std::size_t) noexcept -> std::uint32_t {
            // Query objects belong to the current EGL context. Do not
            // conflate same numeric names from separate guest contexts.
            switch(op) {
                case ARMR_QUERY_GEN: {
                    using Fn=void (APIENTRY *)(GLsizei,GLuint*);
                    const auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glGenQueries"));
                    if(!fn)return GL_INVALID_OPERATION;
                    fn(static_cast<GLsizei>(a),static_cast<GLuint*>(data));break;
                }
                case ARMR_QUERY_DELETE:{
                    using Fn=void (APIENTRY *)(GLsizei,const GLuint*);
                    const auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glDeleteQueries"));
                    if(!fn)return GL_INVALID_OPERATION;
                    fn(static_cast<GLsizei>(a),static_cast<const GLuint*>(data));break;
                }
                case ARMR_QUERY_IS:{
                    using Fn=GLboolean (APIENTRY *)(GLuint);
                    const auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glIsQuery"));
                    if(!fn)return GL_INVALID_OPERATION;
                    *static_cast<GLuint*>(data)=fn(a)!=GL_FALSE?1U:0U;break;
                }
                case ARMR_QUERY_BEGIN:{
                    using Fn=void (APIENTRY *)(GLenum,GLuint);
                    const auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glBeginQuery"));
                    if(!fn)return GL_INVALID_OPERATION;
                    fn(a,b);break;
                }
                case ARMR_QUERY_END:{
                    using Fn=void (APIENTRY *)(GLenum);
                    const auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glEndQuery"));
                    if(!fn)return GL_INVALID_OPERATION;
                    fn(a);break;
                }
                case ARMR_QUERY_INFO:{
                    using Fn=void (APIENTRY *)(GLenum,GLenum,GLint*);
                    const auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glGetQueryiv"));
                    if(!fn)return GL_INVALID_OPERATION;
                    fn(a,b,static_cast<GLint*>(data));break;
                }
                case ARMR_QUERY_OBJECT:{
                    using Fn=void (APIENTRY *)(GLuint,GLenum,GLuint*);
                    const auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glGetQueryObjectuiv"));
                    if(!fn)return GL_INVALID_OPERATION;
                    fn(a,b,static_cast<GLuint*>(data));break;
                }
                default:return GL_INVALID_ENUM;
            }
            return glGetError();
        };
    const ArmrQueryReadFn query_read=[](void* ctx,std::uint64_t a,void* out,
                                       std::size_t n) noexcept -> std::int32_t {
        try{return static_cast<GuestAddressSpace*>(ctx)->Read(a,out,n);}
        catch(...){return 0;}
    };
    for(std::uint32_t op=0;const char* name=armr_query_name_v1(op);++op) {
        if(!registry->Register(name,
                [this,gate,op,name,query_driver,query_read,uniform_query_write](
                    Aarch64ImportRegistry::Registers* r,std::string* dispatch_error) {
                    const auto a=static_cast<std::uint32_t>((*r)[0]);
                    const auto b=static_cast<std::uint32_t>((*r)[1]);
                    const auto guest=(*r)[op<=ARMR_QUERY_DELETE?1:2];
                    (*r)[0]=0;
                    if(!gate(name,dispatch_error))return false;
                    std::uint64_t result=0;
                    const auto status=armr_query_dispatch_v1(op,a,b,guest,&result,memory_,
                                                           query_driver,query_read,uniform_query_write);
                    if(status==ARMR_QUERY_BAD_MEMORY) {
                        SetError(dispatch_error,std::string(name)+" guest query memory is invalid");
                        return false;
                    }
                    LatchGuestGlError(status);
                    (*r)[0]=result;
                    return true;
                },error))return false;
    }
    const ArmrResourceDriverFn resource_driver =
        [](void*,std::uint32_t op,const std::uint32_t* a,void* out) noexcept -> std::uint32_t {
            switch(op) {
                case ARMR_RESOURCE_LAYER:{
                    using Fn=void (APIENTRY *)(GLenum,GLenum,GLuint,GLint,GLint);
                    const auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glFramebufferTextureLayer"));
                    if(!fn||LogicalWindowBound(a[0]))return GL_INVALID_OPERATION;
                    fn(a[0],a[1],a[2],static_cast<GLint>(a[3]),static_cast<GLint>(a[4]));break;
                }
                case ARMR_RESOURCE_MULTISAMPLE:{
                    using Fn=void (APIENTRY *)(GLenum,GLsizei,GLenum,GLsizei,GLsizei);
                    const auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glRenderbufferStorageMultisample"));
                    if(!fn)return GL_INVALID_OPERATION;
                    fn(a[0],static_cast<GLsizei>(a[1]),a[2],static_cast<GLsizei>(a[3]),static_cast<GLsizei>(a[4]));break;
                }
                case ARMR_RESOURCE_IS_VAO:{
                    using Fn=GLboolean (APIENTRY *)(GLuint);
                    const auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glIsVertexArray"));
                    if(!fn)return GL_INVALID_OPERATION;
                    *static_cast<GLuint*>(out)=fn(a[0])!=GL_FALSE?1U:0U;break;
                }
                case ARMR_RESOURCE_BUFFER_IV:
                    glGetBufferParameteriv(a[0],a[1],static_cast<GLint*>(out));break;
                case ARMR_RESOURCE_BUFFER_I64V:{
                    using Fn=void (APIENTRY *)(GLenum,GLenum,GLint64*);
                    const auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glGetBufferParameteri64v"));
                    if(!fn)return GL_INVALID_OPERATION;
                    fn(a[0],a[1],static_cast<GLint64*>(out));break;
                }
                default:return GL_INVALID_ENUM;
            }
            return glGetError();
        };
    for(std::uint32_t op=0;const char* name=armr_resource_name_v1(op);++op) {
        if(!registry->Register(name,
                [this,gate,op,name,resource_driver,state_write](
                    Aarch64ImportRegistry::Registers* r,std::string* dispatch_error) {
                    std::array<std::uint64_t,5> args{};
                    std::copy_n(r->general.begin(),args.size(),args.begin());
                    (*r)[0]=0;
                    if(!gate(name,dispatch_error))return false;
                    std::unique_lock texture_lock(texture_mutex_,std::defer_lock);
                    if (op==ARMR_RESOURCE_LAYER) {
                        texture_lock.lock();
                        const auto texture=static_cast<std::uint32_t>(args[2]);
                        if (texture && !armr_texture_has_v1(texture_objects_.get(),texture)) {
                            LatchInvalidOperationError();
                            return true;
                        }
                    }
                    std::uint64_t result=0;
                    const auto status=armr_resource_dispatch_v1(op,args.data(),&result,memory_,
                                                              resource_driver,state_write);
                    if(status==ARMR_RESOURCE_BAD_MEMORY) {
                        SetError(dispatch_error,std::string(name)+" output is unwritable");
                        return false;
                    }
                    LatchGuestGlError(status);
                    (*r)[0]=result;
                    return true;
                },error))return false;
    }
    // Rust owns the complete argument/result contract for this ES3.1
    // family. Native callbacks receive only GL scalars and bounded Rust
    // scratch pointers; no guest address is cast to a native pointer.
    struct ComputeContext {
        GuestAddressSpace* memory;
        decltype(eglGetProcAddress(nullptr)) proc;
    };
    const ArmrComputeDriverFn compute_driver =
        [](void* context,std::uint32_t op,const ArmrComputeCallV1* c) noexcept -> std::uint32_t {
            const auto proc=static_cast<ComputeContext*>(context)->proc;
            if (!proc || !c) return GL_INVALID_OPERATION;
            const auto* a=c->args;
            switch(op) {
                case ARMR_COMPUTE_DISPATCH:{
                    using Fn=void(APIENTRY*)(GLuint,GLuint,GLuint);
                    reinterpret_cast<Fn>(proc)(static_cast<GLuint>(a[0]),static_cast<GLuint>(a[1]),
                                               static_cast<GLuint>(a[2]));
                    break;
                }
                case ARMR_COMPUTE_INDIRECT:{
                    // Check the real bound indirect buffer before a GPU
                    // fetch; the signed/aligned offset was validated in Rust.
                    constexpr GLenum target=0x90ee, binding=0x90ef;
                    GLint bound=0;
                    glGetIntegerv(binding,&bound);
                    if (const auto e=glGetError()) return e;
                    if (!bound) return GL_INVALID_OPERATION;
                    using SizeFn=void(APIENTRY*)(GLenum,GLenum,GLint64*);
                    const auto size_fn=reinterpret_cast<SizeFn>(eglGetProcAddress("glGetBufferParameteri64v"));
                    if (!size_fn) return GL_INVALID_OPERATION;
                    GLint64 bytes=0;
                    size_fn(target,GL_BUFFER_SIZE,&bytes);
                    if (const auto e=glGetError()) return e;
                    if (bytes<0 || a[0]>static_cast<std::uint64_t>(bytes) ||
                        static_cast<std::uint64_t>(bytes)-a[0]<12) return GL_INVALID_OPERATION;
                    using Fn=void(APIENTRY*)(GLintptr);
                    reinterpret_cast<Fn>(proc)(static_cast<GLintptr>(a[0]));
                    break;
                }
                case ARMR_COMPUTE_BIND_IMAGE:{
                    using Fn=void(APIENTRY*)(GLuint,GLuint,GLint,GLboolean,GLint,GLenum,GLenum);
                    reinterpret_cast<Fn>(proc)(static_cast<GLuint>(a[0]),static_cast<GLuint>(a[1]),
                        static_cast<GLint>(a[2]),static_cast<GLboolean>(a[3]),static_cast<GLint>(a[4]),
                        static_cast<GLenum>(a[5]),static_cast<GLenum>(a[6]));
                    break;
                }
                case ARMR_COMPUTE_BARRIER:
                case ARMR_COMPUTE_BARRIER_REGION:{
                    using Fn=void(APIENTRY*)(GLbitfield);
                    reinterpret_cast<Fn>(proc)(static_cast<GLbitfield>(a[0]));
                    break;
                }
                case ARMR_COMPUTE_INTERFACE_IV:{
                    using Fn=void(APIENTRY*)(GLuint,GLenum,GLenum,GLint*);
                    reinterpret_cast<Fn>(proc)(static_cast<GLuint>(a[0]),static_cast<GLenum>(a[1]),
                        static_cast<GLenum>(a[2]),static_cast<GLint*>(c->output));
                    break;
                }
                case ARMR_COMPUTE_RESOURCE_INDEX:{
                    using Fn=GLuint(APIENTRY*)(GLuint,GLenum,const GLchar*);
                    *static_cast<GLuint*>(c->output)=reinterpret_cast<Fn>(proc)(
                        static_cast<GLuint>(a[0]),static_cast<GLenum>(a[1]),c->name);
                    break;
                }
                case ARMR_COMPUTE_RESOURCE_LOCATION:{
                    using Fn=GLint(APIENTRY*)(GLuint,GLenum,const GLchar*);
                    *static_cast<GLint*>(c->output)=reinterpret_cast<Fn>(proc)(
                        static_cast<GLuint>(a[0]),static_cast<GLenum>(a[1]),c->name);
                    break;
                }
                case ARMR_COMPUTE_RESOURCE_NAME:{
                    using Fn=void(APIENTRY*)(GLuint,GLenum,GLuint,GLsizei,GLsizei*,GLchar*);
                    reinterpret_cast<Fn>(proc)(static_cast<GLuint>(a[0]),static_cast<GLenum>(a[1]),
                        static_cast<GLuint>(a[2]),static_cast<GLsizei>(a[3]),
                        reinterpret_cast<GLsizei*>(c->written),static_cast<GLchar*>(c->output));
                    break;
                }
                case ARMR_COMPUTE_RESOURCE_IV:{
                    using Fn=void(APIENTRY*)(GLuint,GLenum,GLuint,GLsizei,const GLenum*,GLsizei,GLsizei*,GLint*);
                    reinterpret_cast<Fn>(proc)(static_cast<GLuint>(a[0]),static_cast<GLenum>(a[1]),
                        static_cast<GLuint>(a[2]),static_cast<GLsizei>(a[3]),
                        reinterpret_cast<const GLenum*>(c->properties),static_cast<GLsizei>(a[5]),
                        reinterpret_cast<GLsizei*>(c->written),static_cast<GLint*>(c->output));
                    break;
                }
                default:return GL_INVALID_ENUM;
            }
            return glGetError();
        };
    const ArmrComputeReadFn compute_read=[](void* c,std::uint64_t a,void* d,std::size_t n)
            noexcept -> std::int32_t {
        try{return static_cast<ComputeContext*>(c)->memory->Read(a,d,n);}
        catch(...){return 0;}
    };
    const ArmrComputeWriteFn compute_write=[](void* c,std::uint64_t a,const void* d,std::size_t n)
            noexcept -> std::int32_t {
        auto* memory=static_cast<ComputeContext*>(c)->memory;
        try{return d ? memory->Write(a,d,n) : memory->IsWritableRange(a,n);}
        catch(...){return 0;}
    };
    for(std::uint32_t op=0;const char* name=armr_compute_name_v1(op);++op) {
        if(!registry->Register(name,
                [this,gate,op,name,compute_driver,compute_read,compute_write](
                    Aarch64ImportRegistry::Registers* r,std::string* dispatch_error) {
                    std::array<std::uint64_t,8> args{};
                    std::copy_n(r->general.begin(),args.size(),args.begin());
                    (*r)[0]=op==ARMR_COMPUTE_RESOURCE_INDEX ? static_cast<std::uint64_t>(UINT32_MAX) :
                            op==ARMR_COMPUTE_RESOURCE_LOCATION ? UINT64_MAX : 0;
                    if(!gate(name,dispatch_error))return false;
                    auto proc=HasGles31()?eglGetProcAddress(name):nullptr;
                    if(!proc) {
                        LatchInvalidOperationError();
                        return true; // unsupported profile, no guest output
                    }
                    // Preserve the established guest object boundary. The
                    // actual GL driver validates each owned object's state.
                    std::unique_lock texture_lock(texture_mutex_,std::defer_lock);
                    if (op==ARMR_COMPUTE_BIND_IMAGE) {
                        texture_lock.lock();
                        const auto texture=static_cast<GLuint>(args[1]);
                        if (texture && !armr_texture_has_v1(texture_objects_.get(),texture)) {
                            SetError(dispatch_error,std::string(name)+" texture is not owned");
                            return false;
                        }
                    }
                    if (op>=ARMR_COMPUTE_INTERFACE_IV &&
                        !OwnsProgram(static_cast<GLuint>(args[0]))) {
                        SetError(dispatch_error,std::string(name)+" program is not owned");
                        return false;
                    }
                    if (op==ARMR_COMPUTE_DISPATCH || op==ARMR_COMPUTE_INDIRECT) {
                        const auto program=CurrentProgram();
                        if (program && !OwnsProgram(program)) {
                            SetError(dispatch_error,std::string(name)+" program is not owned");
                            return false;
                        }
                    }
                    ComputeContext context{memory_,proc};
                    std::uint64_t result=(*r)[0];
                    const auto status=armr_compute_dispatch_v1(op,args.data(),&result,&context,
                        compute_driver,compute_read,compute_write);
                    if(status==ARMR_COMPUTE_BAD_MEMORY) {
                        SetError(dispatch_error,std::string(name)+" guest resource memory is invalid");
                        return false;
                    }
                    LatchGuestGlError(status);
                    (*r)[0]=result;
                    return true;
                },error))return false;
    }
    const ArmrQueryDriverFn feedback_driver =
        [](void*,std::uint32_t op,std::uint32_t a,std::uint32_t b,
           void* data,std::size_t) noexcept -> std::uint32_t {
            switch(op) {
                case 0:{
                    using Fn=void (APIENTRY *)(GLsizei,GLuint*);
                    const auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glGenTransformFeedbacks"));
                    if(!fn)return GL_INVALID_OPERATION;
                    fn(static_cast<GLsizei>(a),static_cast<GLuint*>(data));break;
                }
                case 1:{
                    using Fn=void (APIENTRY *)(GLsizei,const GLuint*);
                    const auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glDeleteTransformFeedbacks"));
                    if(!fn)return GL_INVALID_OPERATION;
                    fn(static_cast<GLsizei>(a),static_cast<const GLuint*>(data));break;
                }
                case 2:{
                    using Fn=GLboolean (APIENTRY *)(GLuint);
                    const auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glIsTransformFeedback"));
                    if(!fn)return GL_INVALID_OPERATION;
                    *static_cast<GLuint*>(data)=fn(a)!=GL_FALSE?1U:0U;break;
                }
                case 3:{
                    using Fn=void (APIENTRY *)(GLenum,GLuint);
                    const auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glBindTransformFeedback"));
                    if(!fn)return GL_INVALID_OPERATION;
                    fn(a,b);break;
                }
                case 4:{
                    using Fn=void (APIENTRY *)(GLenum);
                    const auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glBeginTransformFeedback"));
                    if(!fn)return GL_INVALID_OPERATION;
                    fn(a);break;
                }
                case 5:case 6:case 7:{
                    using Fn=void (APIENTRY *)();
                    const char* names[]={"glEndTransformFeedback","glPauseTransformFeedback","glResumeTransformFeedback"};
                    const auto fn=reinterpret_cast<Fn>(eglGetProcAddress(names[op-5]));
                    if(!fn)return GL_INVALID_OPERATION;
                    fn();break;
                }
                default:return GL_INVALID_ENUM;
            }
            return glGetError();
        };
    for(std::uint32_t op=0;const char* name=armr_feedback_name_v1(op);++op) {
        if(!registry->Register(name,
                [this,gate,op,name,feedback_driver,query_read,uniform_query_write](
                    Aarch64ImportRegistry::Registers* r,std::string* dispatch_error) {
                    const auto a=static_cast<std::uint32_t>((*r)[0]);
                    const auto b=static_cast<std::uint32_t>((*r)[1]);
                    const auto guest=(*r)[1];(*r)[0]=0;
                    if(!gate(name,dispatch_error))return false;
                    std::uint64_t result=0;
                    const auto status=armr_feedback_dispatch_v1(op,a,b,guest,&result,memory_,
                                                               feedback_driver,query_read,uniform_query_write);
                    if(status==ARMR_QUERY_BAD_MEMORY) {
                        SetError(dispatch_error,std::string(name)+" guest object memory is invalid");
                        return false;
                    }
                    LatchGuestGlError(status);
                    (*r)[0]=result;
                    return true;
                },error))return false;
    }
    if(!registry->Register("glTransformFeedbackVaryings",
            [this,gate,query_read](Aarch64ImportRegistry::Registers* r,std::string* dispatch_error) {
                const auto program=static_cast<GLuint>((*r)[0]);
                const auto count=static_cast<GLsizei>((*r)[1]);
                const auto guest=(*r)[2];const auto mode=static_cast<GLenum>((*r)[3]);(*r)[0]=0;
                if(!gate("glTransformFeedbackVaryings",dispatch_error))return false;
                const ArmrVaryingsDriverFn issue=[](void*,std::uint32_t p,std::int32_t n,
                    const char* const* names,std::uint32_t m) noexcept -> std::uint32_t {
                    using Fn=void (APIENTRY *)(GLuint,GLsizei,const GLchar* const*,GLenum);
                    const auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glTransformFeedbackVaryings"));
                    if(!fn)return GL_INVALID_OPERATION;
                    fn(p,n,names,m);return glGetError();
                };
                const auto status=armr_feedback_varyings_v1(program,count,guest,mode,memory_,issue,query_read);
                if(status==ARMR_QUERY_BAD_MEMORY) {
                    SetError(dispatch_error,"glTransformFeedbackVaryings guest names are unreadable");return false;
                }
                LatchGuestGlError(status);
                return true;
            },error))return false;
    if(!registry->Register("glGetTransformFeedbackVarying",
            [this,gate,uniform_query_write,uniform_status](
                Aarch64ImportRegistry::Registers* r,std::string* dispatch_error) {
                const auto program=static_cast<GLuint>((*r)[0]);
                const auto index=static_cast<GLuint>((*r)[1]);
                const auto capacity=static_cast<GLsizei>((*r)[2]);
                const std::uint64_t out[]{(*r)[3],(*r)[4],(*r)[5],(*r)[6]};(*r)[0]=0;
                constexpr const char* name="glGetTransformFeedbackVarying";
                if(!gate(name,dispatch_error))return false;
                const ArmrUniformQueryFn issue=[](void*,std::uint32_t op,std::uint32_t p,
                    std::uint32_t i,std::uint32_t,void* data,std::size_t cap,ArmrUniformMetaV1* meta)
                    noexcept -> std::uint32_t {
                    if(op!=1)return GL_INVALID_ENUM;
                    using Fn=void(APIENTRY *)(GLuint,GLuint,GLsizei,GLsizei*,GLsizei*,GLenum*,GLchar*);
                    const auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glGetTransformFeedbackVarying"));
                    if(!fn)return GL_INVALID_OPERATION;
                    fn(p,i,static_cast<GLsizei>(cap),&meta->length,&meta->count,&meta->type,static_cast<GLchar*>(data));
                    return glGetError();
                };
                return uniform_status(name,armr_uniform_active_v1(0,program,index,capacity,out,memory_,
                    issue,uniform_query_write),dispatch_error);
            },error))return false;
    // GLES1-only hint targets have no GLES2/3 meaning; accept them without
    // touching the host context.
    constexpr GLenum kPerspectiveCorrectionHint = 0x8190;
    constexpr GLenum kFogHint = 0x8191;
    constexpr GLenum kPointSmoothHint = 0x8B61;
    constexpr GLenum kLineSmoothHint = 0x8B62;
    constexpr std::size_t kMaxBufferData = 64U * 1024U * 1024U;

    if (!registry->Register(
            "glHint",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLenum target = static_cast<GLenum>((*registers)[0]);
                const GLenum mode = static_cast<GLenum>((*registers)[1]);
                (*registers)[0] = 0;
                if (target == kPerspectiveCorrectionHint ||
                    target == kFogHint || target == kPointSmoothHint ||
                    target == kLineSmoothHint)
                    return true;
                if (!gate("glHint", dispatch_error)) return false;
                glHint(target, mode);
                return CheckGlCall("glHint", dispatch_error);
            },
            error))
        return false;




    // Texture namespace and parameter extents are Rust-owned. Driver
    // callbacks are synchronous and receive only native scratch memory.
    const ArmrTextureDriver texture_driver=[](void* ctx,std::uint32_t op,
            const std::uint32_t* a,void* data) noexcept -> std::uint32_t {
        switch(op) {
            case ARMR_TEXTURE_GEN:glGenTextures(static_cast<GLsizei>(a[0]),static_cast<GLuint*>(data));break;
            case ARMR_TEXTURE_DELETE:glDeleteTextures(static_cast<GLsizei>(a[0]),static_cast<const GLuint*>(data));break;
            case ARMR_TEXTURE_BIND:glBindTexture(a[0],a[1]);break;
            case ARMR_TEXTURE_IS:*static_cast<GLuint*>(data)=glIsTexture(a[0])!=GL_FALSE;break;
            case ARMR_TEXTURE_I:glTexParameteri(a[0],a[1],std::bit_cast<GLint>(*static_cast<const std::uint32_t*>(data)));break;
            case ARMR_TEXTURE_F:glTexParameterf(a[0],a[1],std::bit_cast<GLfloat>(*static_cast<const std::uint32_t*>(data)));break;
            case ARMR_TEXTURE_IV:glTexParameteriv(a[0],a[1],static_cast<const GLint*>(data));break;
            case ARMR_TEXTURE_FV:glTexParameterfv(a[0],a[1],static_cast<const GLfloat*>(data));break;
            case ARMR_TEXTURE_GET_IV:glGetTexParameteriv(a[0],a[1],static_cast<GLint*>(data));break;
            case ARMR_TEXTURE_GET_FV:glGetTexParameterfv(a[0],a[1],static_cast<GLfloat*>(data));break;
            case ARMR_TEXTURE_IIV:{
                using Fn=void(APIENTRY*)(GLenum,GLenum,const GLint*);
                auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glTexParameterIiv"));
                if(!fn)return GL_INVALID_OPERATION;
                fn(a[0],a[1],static_cast<const GLint*>(data));break;
            }
            case ARMR_TEXTURE_IUIV:{
                using Fn=void(APIENTRY*)(GLenum,GLenum,const GLuint*);
                auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glTexParameterIuiv"));
                if(!fn)return GL_INVALID_OPERATION;
                fn(a[0],a[1],static_cast<const GLuint*>(data));break;
            }
            case ARMR_TEXTURE_GET_IIV:{
                using Fn=void(APIENTRY*)(GLenum,GLenum,GLint*);
                auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glGetTexParameterIiv"));
                if(!fn)return GL_INVALID_OPERATION;
                fn(a[0],a[1],static_cast<GLint*>(data));break;
            }
            case ARMR_TEXTURE_GET_IUIV:{
                using Fn=void(APIENTRY*)(GLenum,GLenum,GLuint*);
                auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glGetTexParameterIuiv"));
                if(!fn)return GL_INVALID_OPERATION;
                fn(a[0],a[1],static_cast<GLuint*>(data));break;
            }
            default:return GL_INVALID_ENUM;
        }
        const auto status=glGetError();
        if(status==GL_NO_ERROR && op==ARMR_TEXTURE_DELETE) {
            const auto* names=static_cast<const GLuint*>(data);
            auto* g=static_cast<NativeGles*>(ctx);
            for(std::uint32_t i=0;i<a[0];++i)
                armr_texture_levels_forget_v1(g->texture_levels_.get(),names[i]);
        }
        return status;
    };
    const ArmrTextureRead texture_read=[](void* c,std::uint64_t a,void* d,std::size_t n)
            noexcept -> std::int32_t {
        try{return static_cast<NativeGles*>(c)->memory_->Read(a,d,n);}catch(...){return 0;}
    };
    const ArmrTextureWrite texture_write=[](void* c,std::uint64_t a,const void* d,std::size_t n)
            noexcept -> std::int32_t {
        try{auto* m=static_cast<NativeGles*>(c)->memory_;return d?m->Write(a,d,n):m->IsWritableRange(a,n);}catch(...){return 0;}
    };
    for(std::uint32_t op=0;const char* name=armr_texture_name_v1(op);++op) {
        if(!registry->Register(name,
                [this,gate,op,name,texture_driver,texture_read,texture_write](
                    Aarch64ImportRegistry::Registers* r,std::string* dispatch_error) {
                    std::array<std::uint64_t,3> args{};
                    std::copy_n(r->general.begin(),args.size(),args.begin());
                    const auto v0=r->vector[0][0];
                    (*r)[0]=0;
                    if(!gate(name,dispatch_error))return false;
                    if(op>=ARMR_TEXTURE_IIV&&(!HasGlesCoreMinor('2')||!eglGetProcAddress(name))) {
                        LatchInvalidOperationError();
                        return true;
                    }
                    std::lock_guard lock(texture_mutex_);
                    std::uint64_t result=0;
                    const auto status=armr_texture_dispatch_v1(texture_objects_.get(),op,args.data(),v0,
                        &result,this,texture_driver,texture_read,texture_write);
                    if(status==ARMR_TEXTURE_BAD_MEMORY) {
                        SetError(dispatch_error,std::string(name)+(op==ARMR_TEXTURE_GEN?
                            " guest output is invalid":op==ARMR_TEXTURE_DELETE?
                            " guest input is invalid":" guest texture memory is invalid"));
                        return false;
                    }
                    LatchGuestGlError(status);
                    (*r)[0]=result;
                    return true;
                },error))return false;
    }
    // Rust owns the shared guest buffer name registry, exact bounded
    // staging and map-retirement transitions. Native GL owns realized state.
    const ArmrBufferDriver buffer_driver=[](void*,std::uint32_t op,const std::uint64_t* a,
            void* data,std::uint64_t* result) noexcept -> std::uint32_t {
        switch(op) {
            case ARMR_BUF_GEN:glGenBuffers(static_cast<GLsizei>(a[0]),static_cast<GLuint*>(data));break;
            case ARMR_BUF_DELETE:glDeleteBuffers(static_cast<GLsizei>(a[0]),static_cast<const GLuint*>(data));break;
            case ARMR_BUF_IS:*result=glIsBuffer(static_cast<GLuint>(a[0]))!=GL_FALSE;break;
            case ARMR_BUF_BIND:glBindBuffer(static_cast<GLenum>(a[0]),static_cast<GLuint>(a[1]));break;
            case ARMR_BUF_DATA:glBufferData(static_cast<GLenum>(a[0]),static_cast<GLsizeiptr>(a[1]),data,static_cast<GLenum>(a[3]));break;
            case ARMR_BUF_SUB_DATA:glBufferSubData(static_cast<GLenum>(a[0]),static_cast<GLintptr>(a[1]),static_cast<GLsizeiptr>(a[2]),data);break;
            case ARMR_BUF_STORAGE:{
                using Fn=void(APIENTRY*)(GLenum,GLsizeiptr,const void*,GLbitfield);
                const auto fn=reinterpret_cast<Fn>(eglGetProcAddress("glBufferStorageEXT"));
                if(!fn)return GL_INVALID_OPERATION;
                fn(static_cast<GLenum>(a[0]),static_cast<GLsizeiptr>(a[1]),data,static_cast<GLbitfield>(a[3]));break;
            }
            case ARMR_BUF_COPY:glCopyBufferSubData(static_cast<GLenum>(a[0]),static_cast<GLenum>(a[1]),
                    static_cast<GLintptr>(a[2]),static_cast<GLintptr>(a[3]),static_cast<GLsizeiptr>(a[4]));break;
            case ARMR_BUF_BIND_BASE:glBindBufferBase(static_cast<GLenum>(a[0]),static_cast<GLuint>(a[1]),static_cast<GLuint>(a[2]));break;
            case ARMR_BUF_BIND_RANGE:glBindBufferRange(static_cast<GLenum>(a[0]),static_cast<GLuint>(a[1]),static_cast<GLuint>(a[2]),
                    static_cast<GLintptr>(a[3]),static_cast<GLsizeiptr>(a[4]));break;
            default:return GL_INVALID_ENUM;
        }
        return glGetError();
    };
    const ArmrBufferRead buffer_read=[](void* ctx,std::uint64_t a,void* data,std::size_t n) noexcept -> std::int32_t {
        try{return static_cast<NativeGles*>(ctx)->memory_->Read(a,data,n);}catch(...){return 0;}
    };
    const ArmrBufferWrite buffer_write=[](void* ctx,std::uint64_t a,const void* data,std::size_t n) noexcept -> std::int32_t {
        auto* mem=static_cast<NativeGles*>(ctx)->memory_;
        try{return data?mem->Write(a,data,n):mem->IsWritableRange(a,n);}catch(...){return 0;}
    };
    const ArmrBufferCurrent buffer_current=[](void* ctx,std::uint32_t target,ArmrBoundBuffer* info) noexcept -> std::uint32_t {
        const GLenum binding=BufferBindingPname(target);
        if(!binding)return GL_INVALID_ENUM;
        GLint name=0;glGetIntegerv(binding,&name);
        if(const auto e=glGetError())return e;
        if(!name)return GL_INVALID_OPERATION;
        GLint size=0;
        glGetBufferParameteriv(target,GL_BUFFER_SIZE,&size);
        if(const auto e=glGetError())return e;
        if(size<0)return GL_INVALID_OPERATION;
        ArmrMappedBuffer map{};
        const auto mapped=armr_mapped_buffers_get_v1(static_cast<NativeGles*>(ctx)->mapped_range_buffers_.get(),
            static_cast<GLuint>(name),&map)!=0;
        *info={static_cast<GLuint>(name),mapped?1u:0u,static_cast<std::uint64_t>(size)};
        return GL_NO_ERROR;
    };
    const ArmrBufferRetire buffer_retire=[](void* ctx,std::uint32_t id) noexcept {
        static_cast<NativeGles*>(ctx)->ForgetMappedBufferLocked(id);
    };
    for(std::uint32_t op=0;const char* name=armr_gl_buffer_name_v1(op);++op) {
        if(!registry->Register(name,[this,gate,op,name,buffer_driver,buffer_read,buffer_write,buffer_current,buffer_retire](
                Registers* r,std::string* dispatch_error) {
            std::array<std::uint64_t,5> args{};
            std::copy_n(r->general.begin(),args.size(),args.begin());(*r)[0]=0;
            if(!gate(name,dispatch_error))return false;
            if((op==ARMR_BUF_STORAGE&&!HasBufferStorageExtension())||
                (op>=ARMR_BUF_COPY&&!HasGlesCoreMinor('0'))) {
                LatchInvalidOperationError();return true;
            }
            std::lock_guard map_lock(mapped_range_mutex_);
            std::uint64_t result=0;
            const auto status=armr_gl_buffer_dispatch_v1(guest_buffers_.get(),op,args.data(),&result,this,
                buffer_driver,buffer_read,buffer_write,buffer_current,buffer_retire);
            if(status==ARMR_BUF_BAD_MEMORY) {
                SetError(dispatch_error,std::string(name)+" guest buffer memory is invalid");return false;
            }
            LatchGuestGlError(status);(*r)[0]=result;return true;
        },error))return false;
    }
    if(!registry->Register("glBufferStorageEXT",
        [registry](Registers* r,std::string* e){return registry->Dispatch("glBufferStorage",r,e);},error))return false;
    if (!registry->Register(
            "glGenVertexArrays",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLsizei count =
                    static_cast<GLsizei>((*registers)[0]);
                const std::uint64_t output = (*registers)[1];
                (*registers)[0] = 0;
                if (count < 0) {
                    SetError(dispatch_error,
                             "glGenVertexArrays count is negative");
                    return false;
                }
                std::vector<GLuint> names(static_cast<std::size_t>(count),
                                          0);
                if (!gate("glGenVertexArrays", dispatch_error))
                    return false;
                glGenVertexArrays(count, names.data());
                if (!CheckGlCall("glGenVertexArrays", dispatch_error))
                    return false;
                const auto ctx = CurrentVertexContext();
                for (GLuint name : names)
                    if (name != 0) ctx->vao_names.insert(name);
                if (count != 0 && output != 0 &&
                    !memory_->Write(output, names.data(),
                                    names.size() * sizeof(GLuint))) {
                    SetError(dispatch_error,
                             "glGenVertexArrays output is unwritable");
                    return false;
                }
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glBindVertexArray",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLuint array = static_cast<GLuint>((*registers)[0]);
                (*registers)[0] = 0;
                if (!gate("glBindVertexArray", dispatch_error)) return false;
                const auto ctx = CurrentVertexContext();
                if (array != 0 && !ctx->vao_names.contains(array)) {
                    SetError(dispatch_error,
                             "glBindVertexArray name is not owned");
                    return false;
                }
                glBindVertexArray(array);
                if (!CheckGlCall("glBindVertexArray", dispatch_error)) return false;
                ctx->vao = array;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glDeleteVertexArrays",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLsizei count =
                    static_cast<GLsizei>((*registers)[0]);
                const std::uint64_t names = (*registers)[1];
                (*registers)[0] = 0;
                if (count < 0) {
                    SetError(dispatch_error,
                             "glDeleteVertexArrays count is negative");
                    return false;
                }
                std::vector<GLuint> owned(
                    static_cast<std::size_t>(count), 0);
                if (count != 0 && names != 0 &&
                    !memory_->Read(names, owned.data(),
                                   owned.size() * sizeof(GLuint))) {
                    SetError(dispatch_error,
                             "glDeleteVertexArrays names are unreadable");
                    return false;
                }
                if (!gate("glDeleteVertexArrays", dispatch_error))
                    return false;
                glDeleteVertexArrays(count,
                                     count != 0 ? owned.data() : nullptr);
                if (!CheckGlCall("glDeleteVertexArrays", dispatch_error)) return false;
                const auto ctx = CurrentVertexContext();
                for (const GLuint name : owned) {
                    if (!name) continue; // The default VAO is never deleted.
                    ctx->vao_names.erase(name);
                    if (ctx->vao == name) ctx->vao = 0;
                    armr_vertex_table_delete_vao_v1(ctx->table, name);
                    ctx->staging_by_vao.erase(name);
                }
                return true;
            },
            error))
        return false;
    // cocos2d-android exposes the vertex-array entry points as exported
    // function-pointer variables (weak data symbols the guest links
    // against): glGenVertexArraysOESEXT and siblings. Register each as a
    // data address whose pointee is this registry's callable trampoline
    // so Renderer::setupVBOAndVAO's indirect call lands in the handlers
    // above.
    // cocos2d's loader assigns the OESEXT pointer variables from
    // eglGetProcAddress; answer every naming variant it may query so
    // its own assignment keeps a working trampoline.
    for (const char* alias : {"glGenVertexArraysOES", "glGenVertexArraysEXT",
                              "glBindVertexArrayOES", "glBindVertexArrayEXT",
                              "glDeleteVertexArraysOES",
                              "glDeleteVertexArraysEXT"}) {
        const char* target =
            alias[2] == 'B'
                ? "glBindVertexArray"
                : (alias[2] == 'D' ? "glDeleteVertexArrays"
                                   : "glGenVertexArrays");
        if (!registry->Register(
                alias,
                [registry, target](Aarch64ImportRegistry::Registers*
                                       registers,
                                   std::string* dispatch_error) {
                    return registry->Dispatch(target, registers,
                                              dispatch_error);
                },
                error))
            return false;
    }
    vao_trampoline_names_ = {"glGenVertexArraysOESEXT",
                             "glBindVertexArrayOESEXT",
                             "glDeleteVertexArraysOESEXT"};
    vao_trampoline_targets_ = {"glGenVertexArrays", "glBindVertexArray",
                               "glDeleteVertexArrays"};
    for (std::size_t index = 0; index < vao_trampoline_names_.size();
         ++index) {
        heap_->SetAllocDebugTag("gles-vao");
        const std::uint64_t slot = heap_->Allocate(sizeof(std::uint64_t));
        heap_->SetAllocDebugTag(nullptr);
        if (slot == 0) {
            SetError(error,
                     "native GLES VAO function-pointer slot failed");
            return false;
        }
        vao_slots_.push_back(slot);
        if (!registry->RegisterDataAddress(vao_trampoline_names_[index],
                                           slot, error))
            return false;
    }
    // ------------------------------------------------------------------
    // GLES3 surface. Unity's GfxDeviceGLES3 resolves these through
    // dlsym/eglGetProcAddress; a missing name resolves NULL and disables the
    // whole upload/draw path that depends on it (buffer streaming, copy
    // staging, instanced/base-vertex draws, fences, samplers, uniform
    // blocks, 3D textures, indexed state, unsigned uniforms).
    // ------------------------------------------------------------------
    const auto buffer_binding_pname = BufferBindingPname;
    const auto read_stack_arg = [this](
                                    Aarch64ImportRegistry::Registers*
                                        registers,
                                    std::size_t index,
                                    std::uint64_t* out) {
        return memory_->Read(registers->stack_pointer + index * 8, out, 8);
    };

    const auto map_buffer = [this, gate, buffer_binding_pname](
                Aarch64ImportRegistry::Registers* registers,
                std::string* dispatch_error, bool whole) {
                const GLenum target = static_cast<GLenum>((*registers)[0]);
                const std::uint64_t offset = whole ? 0 : (*registers)[1];
                std::uint64_t length = whole ? 0 : (*registers)[2];
                const std::uint32_t oes_access = static_cast<std::uint32_t>((*registers)[1]);
                const std::uint32_t access = whole ? 2u : static_cast<std::uint32_t>((*registers)[3]);
                (*registers)[0] = 0;
                if (!gate(whole ? "glMapBufferOES" : "glMapBufferRange", dispatch_error)) return false;
                std::lock_guard map_lock(mapped_range_mutex_);
                const auto refuse = [&](GLenum e) {
                    LatchGuestGlError(e);
                    return true; // no guest pointer is returned
                };
                if (whole) {
                    const auto invalid = armr_map_buffer_oes_access_v1(target, oes_access);
                    if (invalid) return refuse(invalid);
                }
                const GLenum binding = buffer_binding_pname(target);
                if (!binding) return refuse(GL_INVALID_ENUM);
                GLint bound_buffer = 0;
                glGetIntegerv(binding, &bound_buffer);
                if (const auto e = glGetError()) return refuse(e);
                if (!bound_buffer) return refuse(GL_INVALID_OPERATION);
                const bool core = HasCoreBufferMapping();
                GLint64 capacity = 0;
                using Size64 = void (APIENTRY*)(GLenum, GLenum, GLint64*);
                const auto size64 = reinterpret_cast<Size64>(eglGetProcAddress("glGetBufferParameteri64v"));
                if (core && size64) size64(target, GL_BUFFER_SIZE, &capacity);
                else {
                    GLint small = 0;
                    glGetBufferParameteriv(target, GL_BUFFER_SIZE, &small);
                    capacity = small;
                }
                if (const auto e = glGetError()) return refuse(e);
                if (capacity < 0) return refuse(GL_INVALID_OPERATION);
                if (whole) length = static_cast<std::uint64_t>(capacity);
                const auto invalid = armr_buffer_map_plan_v1(offset,length,
                        static_cast<std::uint64_t>(capacity),access);
                if (invalid) return refuse(invalid);
                if (armr_mapped_buffers_get_v1(mapped_range_buffers_.get(),
                        static_cast<GLuint>(bound_buffer), nullptr))
                    return refuse(GL_INVALID_OPERATION);
                const auto bytes = static_cast<std::size_t>(length);
                const auto at = static_cast<GLintptr>(offset);
                const auto guest_address = heap_->AllocateAligned(length, 16);
                if (!guest_address) return refuse(GL_OUT_OF_MEMORY);
                const auto fail = [&](GLenum e) {
                    heap_->Release(guest_address, nullptr);
                    return refuse(e ? e : static_cast<GLenum>(GL_INVALID_OPERATION));
                };
                // Write-only maps without invalidation must preserve untouched
                // bytes. Snapshot first without ever reading a WRITE-only host
                // pointer. Immutable stores may forbid a direct READ map;
                // copy their slice to a short-lived driver-readable buffer.
                if ((access & (1u|4u|8u)) == 0) {
                    GLenum snapshot_target = target;
                    GLuint scratch = 0;
                    bool used_scratch = false;
                    GLint previous_read = 0, previous_write = 0;
                    const void* old = DriverMapRange(core, target, at, bytes, 1);
                    GLenum e = glGetError();
                    if (!old || e != GL_NO_ERROR) {
                        // COPY_READ/WRITE_BUFFER are not core ES2 targets.
                        if (!core) return fail(e);
                        used_scratch = true;
                        constexpr GLenum copy_read = 0x8f36, copy_write = 0x8f37;
                        glGetIntegerv(copy_read,&previous_read);
                        glGetIntegerv(copy_write,&previous_write);
                        glGenBuffers(1,&scratch);
                        glBindBuffer(copy_read,static_cast<GLuint>(bound_buffer));
                        glBindBuffer(copy_write,scratch);
                        glBufferData(copy_write,bytes,nullptr,GL_STREAM_DRAW);
                        glCopyBufferSubData(copy_read,copy_write,at,0,bytes);
                        e = glGetError();
                        snapshot_target = copy_write;
                        old = e == GL_NO_ERROR ? DriverMapRange(core, copy_write,0,bytes,1) : nullptr;
                        if (e == GL_NO_ERROR) e = glGetError();
                    }
                    bool copied = false;
                    if (old && e == GL_NO_ERROR) {
                        copied = memory_->Write(guest_address,old,bytes);
                        const auto intact = DriverUnmap(core, snapshot_target);
                        e = glGetError();
                        if (!intact) copied = false;
                    }
                    if (used_scratch) {
                        glBindBuffer(0x8f36,static_cast<GLuint>(previous_read));
                        glBindBuffer(0x8f37,static_cast<GLuint>(previous_write));
                        if (scratch) glDeleteBuffers(1,&scratch);
                    }
                    if (!copied || e != GL_NO_ERROR) return fail(e);
                }
                // Keep the real object mapped; ES state queries, copy, draw,
                // and subsequent unmap therefore observe authoritative state.
                const void* mapped = DriverMapRange(core, target,at,bytes,access);
                const GLenum map_error = glGetError();
                if (!mapped || map_error != GL_NO_ERROR) return fail(map_error);
                if ((access & 1u) && !memory_->Write(guest_address,mapped,bytes)) {
                    (void)DriverUnmap(core, target);
                    return fail(GL_OUT_OF_MEMORY);
                }
                const ArmrMappedBuffer record{guest_address, offset, length, access, 0};
                if (!armr_mapped_buffers_insert_v1(mapped_range_buffers_.get(),
                        static_cast<GLuint>(bound_buffer), record)) {
                    (void)DriverUnmap(core, target);
                    return fail(GL_INVALID_OPERATION);
                }
                (*registers)[0] = guest_address;
                return true;
            };
    for (const auto* name : {"glMapBufferRange", "glMapBufferRangeEXT", "glMapBufferOES"}) {
        const bool whole = std::string_view(name) == "glMapBufferOES";
        if (!registry->Register(name,
                [map_buffer, whole](Aarch64ImportRegistry::Registers* registers,
                                    std::string* dispatch_error) {
                    return map_buffer(registers, dispatch_error, whole);
                }, error)) return false;
    }
    if (!registry->Register(
            "glUnmapBuffer",
            [this, gate, buffer_binding_pname](
                Aarch64ImportRegistry::Registers* registers,
                std::string* dispatch_error) {
                const GLenum target = static_cast<GLenum>((*registers)[0]);
                (*registers)[0] = GL_FALSE;
                if (!gate("glUnmapBuffer", dispatch_error)) return false;
                std::lock_guard map_lock(mapped_range_mutex_);
                const GLenum binding = buffer_binding_pname(target);
                if (!binding) {
                    LatchGuestGlError(GL_INVALID_ENUM);
                    return true;
                }
                GLint bound = 0;
                glGetIntegerv(binding,&bound);
                ArmrMappedBuffer record{};
                if (const auto e = glGetError()) {
                    LatchGuestGlError(e);
                    return true;
                }
                if (!bound || !armr_mapped_buffers_get_v1(mapped_range_buffers_.get(),
                                     static_cast<GLuint>(bound), &record)) {
                    LatchInvalidOperationError();
                    return true;
                }
                const bool core = HasCoreBufferMapping();
                void* host = DriverMapPointer(core, target);
                const auto pointer_error = glGetError();
                bool copied = host != nullptr && pointer_error == GL_NO_ERROR;
                LatchGuestGlError(pointer_error);
                // An explicit-flush map publishes *only* glFlushMappedBufferRange
                // calls. READ-only mappings never write back guest data.
                if (copied && (record.access & 2u) && !(record.access & 16u))
                    copied = memory_->Read(record.guest_address,host,record.length);
                const GLboolean intact = DriverUnmap(core, target);
                const GLenum e = glGetError();
                ForgetMappedBufferLocked(static_cast<GLuint>(bound));
                LatchGuestGlError(e);
                (*registers)[0] = copied && intact && e == GL_NO_ERROR ? GL_TRUE : GL_FALSE;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glFlushMappedBufferRange",
            [this, gate, buffer_binding_pname](
                Aarch64ImportRegistry::Registers* registers,
                std::string* dispatch_error) {
                const GLenum target = static_cast<GLenum>((*registers)[0]);
                const std::uint64_t offset = (*registers)[1];
                const std::uint64_t length = (*registers)[2];
                (*registers)[0] = 0;
                if (!gate("glFlushMappedBufferRange", dispatch_error))
                    return false;
                std::lock_guard map_lock(mapped_range_mutex_);
                const GLenum binding = buffer_binding_pname(target);
                if (!binding) {
                    LatchGuestGlError(GL_INVALID_ENUM);
                    return true;
                }
                GLint bound = 0;
                glGetIntegerv(binding,&bound);
                ArmrMappedBuffer map{};
                if (const auto e = glGetError()) {
                    LatchGuestGlError(e);
                    return true;
                }
                if (!bound || !armr_mapped_buffers_get_v1(mapped_range_buffers_.get(),
                                    static_cast<GLuint>(bound), &map) || !(map.access & 16u)) {
                    LatchInvalidOperationError();
                    return true;
                }
                if (offset > map.length || length > map.length-offset) {
                    LatchInvalidValueError();
                    return true;
                }
                const bool core = HasCoreBufferMapping();
                if (length) {
                    void* host = DriverMapPointer(core, target);
                    const auto pointer_error = glGetError();
                    if (!host || pointer_error) {
                        LatchGuestGlError(pointer_error ? pointer_error : GL_INVALID_OPERATION);
                        return true;
                    }
                    if (!memory_->Read(map.guest_address+offset,
                            static_cast<std::uint8_t*>(host)+offset,length)) {
                        SetError(dispatch_error,"mapped flush storage is no longer available");
                        return false;
                    }
                }
                if (!DriverFlushMap(core, target,static_cast<GLintptr>(offset),static_cast<GLsizeiptr>(length))) {
                    LatchInvalidOperationError();
                    return true;
                }
                const auto e = glGetError();
                LatchGuestGlError(e);
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glGetBufferPointerv",
            [this, gate, buffer_binding_pname](
                Aarch64ImportRegistry::Registers* registers,
                std::string* dispatch_error) {
                const GLenum target = static_cast<GLenum>((*registers)[0]);
                const GLenum pname = static_cast<GLenum>((*registers)[1]);
                const std::uint64_t output = (*registers)[2];
                (*registers)[0] = 0;
                if (!gate("glGetBufferPointerv", dispatch_error)) return false;
                const GLenum binding = buffer_binding_pname(target);
                if (!binding || pname != 0x88bd /* GL_BUFFER_MAP_POINTER */) {
                    LatchGuestGlError(GL_INVALID_ENUM);
                    return true;
                }
                if (!output) {
                    LatchInvalidValueError();
                    return true;
                }
                std::lock_guard map_lock(mapped_range_mutex_);
                GLint bound_buffer = 0;
                glGetIntegerv(binding, &bound_buffer);
                if (const auto e = glGetError()) {
                    LatchGuestGlError(e);
                    return true;
                }
                if (!bound_buffer) {
                    LatchInvalidOperationError();
                    return true;
                }
                ArmrMappedBuffer map{};
                (void)armr_mapped_buffers_get_v1(mapped_range_buffers_.get(),
                                    static_cast<GLuint>(bound_buffer), &map);
                const auto pointer = map.guest_address;
                if (!memory_->Write(output, &pointer, sizeof(pointer))) {
                    SetError(dispatch_error,
                             "glGetBufferPointerv output is unwritable");
                    return false;
                }
                return true;
            },
            error))
        return false;
    for (const auto& alias : {
            std::pair{"glUnmapBufferOES", "glUnmapBuffer"},
            std::pair{"glGetBufferPointervOES", "glGetBufferPointerv"},
            std::pair{"glFlushMappedBufferRangeEXT", "glFlushMappedBufferRange"}}) {
        if (!registry->Register(alias.first,
                [registry, core = alias.second](Aarch64ImportRegistry::Registers* registers,
                                               std::string* dispatch_error) {
                    return registry->Dispatch(core, registers, dispatch_error);
                }, error)) return false;
    }
    // ES3 draw variants.
    if (!registry->Register(
            "glDrawArraysInstanced",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                const GLenum mode = static_cast<GLenum>((*registers)[0]);
                const GLint first = static_cast<GLint>((*registers)[1]);
                const GLsizei count = static_cast<GLsizei>((*registers)[2]);
                const GLsizei instances =
                    static_cast<GLsizei>((*registers)[3]);
                (*registers)[0] = 0;
                if (!gate("glDrawArraysInstanced", dispatch_error))
                    return false;
                InactiveAttributeScope inactive_scope;
                if (count > 0 && instances > 0 && HasEnabledClientVertices()) {
                    const auto program=CurrentVertexProgram();
                    if (first < 0 || !program || !OwnsProgram(program)) {
                        LatchInvalidOperationError();
                        ++draw_call_count_;
                        return true;
                    }
                    const std::uint64_t maximum_vertex =
                        static_cast<std::uint64_t>(first) +
                        static_cast<std::uint64_t>(count) - 1;
                    if (maximum_vertex >
                        std::numeric_limits<std::uint32_t>::max()) {
                        LatchInvalidValueError();
                        ++draw_call_count_;
                        return true;
                    }
                    if (!StageClientVertexAttributes(
                            program, static_cast<std::uint32_t>(maximum_vertex), 0,
                            dispatch_error, static_cast<std::uint32_t>(instances),
                            &inactive_scope))
                        return false;
                }
                EnsureDrawableViewport();
                glDrawArraysInstanced(mode, first, count, instances);
                inactive_scope.Restore();
                LatchDrawGlError("glDrawArraysInstanced");
                ++draw_call_count_;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glDrawElementsInstanced",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t mode =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::int32_t count =
                    static_cast<std::int32_t>((*registers)[1]);
                const std::uint32_t type =
                    static_cast<std::uint32_t>((*registers)[2]);
                const std::uint64_t indices = (*registers)[3];
                const std::int32_t instances =
                    static_cast<std::int32_t>((*registers)[4]);
                (*registers)[0] = 0;
                return DrawIndexedEs3(mode, count, type, indices, instances,
                                      false, 0, false, 0, 0,
                                      "glDrawElementsInstanced",
                                      dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glDrawElementsBaseVertex",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t mode =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::int32_t count =
                    static_cast<std::int32_t>((*registers)[1]);
                const std::uint32_t type =
                    static_cast<std::uint32_t>((*registers)[2]);
                const std::uint64_t indices = (*registers)[3];
                const std::int32_t base_vertex =
                    static_cast<std::int32_t>((*registers)[4]);
                (*registers)[0] = 0;
                return DrawIndexedEs3(mode, count, type, indices, std::nullopt, true,
                                      base_vertex, false, 0, 0,
                                      "glDrawElementsBaseVertex",
                                      dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glDrawElementsBaseVertexOES",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t mode =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::int32_t count =
                    static_cast<std::int32_t>((*registers)[1]);
                const std::uint32_t type =
                    static_cast<std::uint32_t>((*registers)[2]);
                const std::uint64_t indices = (*registers)[3];
                const std::int32_t base_vertex =
                    static_cast<std::int32_t>((*registers)[4]);
                (*registers)[0] = 0;
                return DrawIndexedEs3(mode, count, type, indices, std::nullopt, true,
                                      base_vertex, false, 0, 0,
                                      "glDrawElementsBaseVertexOES",
                                      dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glDrawRangeElements",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t mode =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::uint32_t range_start =
                    static_cast<std::uint32_t>((*registers)[1]);
                const std::uint32_t range_end =
                    static_cast<std::uint32_t>((*registers)[2]);
                const std::int32_t count =
                    static_cast<std::int32_t>((*registers)[3]);
                const std::uint32_t type =
                    static_cast<std::uint32_t>((*registers)[4]);
                const std::uint64_t indices = (*registers)[5];
                (*registers)[0] = 0;
                return DrawIndexedEs3(mode, count, type, indices, std::nullopt, false, 0,
                                      true, range_start, range_end,
                                      "glDrawRangeElements", dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glDrawRangeElementsBaseVertex",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t mode =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::uint32_t range_start =
                    static_cast<std::uint32_t>((*registers)[1]);
                const std::uint32_t range_end =
                    static_cast<std::uint32_t>((*registers)[2]);
                const std::int32_t count =
                    static_cast<std::int32_t>((*registers)[3]);
                const std::uint32_t type =
                    static_cast<std::uint32_t>((*registers)[4]);
                const std::uint64_t indices = (*registers)[5];
                const std::int32_t base_vertex =
                    static_cast<std::int32_t>((*registers)[6]);
                (*registers)[0] = 0;
                return DrawIndexedEs3(mode, count, type, indices, std::nullopt, true,
                                      base_vertex, true, range_start,
                                      range_end,
                                      "glDrawRangeElementsBaseVertex",
                                      dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glDrawElementsInstancedBaseVertex",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t mode =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::int32_t count =
                    static_cast<std::int32_t>((*registers)[1]);
                const std::uint32_t type =
                    static_cast<std::uint32_t>((*registers)[2]);
                const std::uint64_t indices = (*registers)[3];
                const std::int32_t instances =
                    static_cast<std::int32_t>((*registers)[4]);
                const std::int32_t base_vertex =
                    static_cast<std::int32_t>((*registers)[5]);
                (*registers)[0] = 0;
                return DrawIndexedEs3(mode, count, type, indices, instances,
                                      true, base_vertex, false, 0, 0,
                                      "glDrawElementsInstancedBaseVertex",
                                      dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glDrawElementsInstancedBaseVertexOES",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string* dispatch_error) {
                const std::uint32_t mode =
                    static_cast<std::uint32_t>((*registers)[0]);
                const std::int32_t count =
                    static_cast<std::int32_t>((*registers)[1]);
                const std::uint32_t type =
                    static_cast<std::uint32_t>((*registers)[2]);
                const std::uint64_t indices = (*registers)[3];
                const std::int32_t instances =
                    static_cast<std::int32_t>((*registers)[4]);
                const std::int32_t base_vertex =
                    static_cast<std::int32_t>((*registers)[5]);
                (*registers)[0] = 0;
                return DrawIndexedEs3(mode, count, type, indices, instances,
                                      true, base_vertex, false, 0, 0,
                                      "glDrawElementsInstancedBaseVertexOES",
                                      dispatch_error);
            },
            error))
        return false;
    // Integer attribute pointers feed the same per-attribute state table as
    // glVertexAttribPointer so client-array draws stage them identically;
    // when an array buffer is bound the offset forwards to the host.
    if (!registry->Register(
            "glVertexAttribIPointer",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                const GLuint index = static_cast<GLuint>((*registers)[0]);
                const GLint size = static_cast<GLint>((*registers)[1]);
                const GLenum type = static_cast<GLenum>((*registers)[2]);
                const GLsizei stride = static_cast<GLsizei>((*registers)[3]);
                const std::uint64_t pointer = (*registers)[4];
                (*registers)[0] = 0;
                if (!gate("glVertexAttribIPointer", dispatch_error))
                    return false;
                return VertexAttributePointer(index, size, type, false, stride, pointer,
                                              dispatch_error, true);
            },
            error))
        return false;
    if (!registry->Register(
            "glVertexAttribDivisor",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                if (!gate("glVertexAttribDivisor", dispatch_error))
                    return false;
                const auto divisor = static_cast<GLuint>((*registers)[1]);
                glVertexAttribDivisor(static_cast<GLuint>((*registers)[0]), divisor);
                (*registers)[0] = 0;
                if (!CheckGlCall("glVertexAttribDivisor", dispatch_error)) return false;
                if (divisor) CurrentVertexContext()->used_divisor = true;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glVertexAttribI4i",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                if (!gate("glVertexAttribI4i", dispatch_error)) return false;
                glVertexAttribI4i(static_cast<GLuint>((*registers)[0]),
                                  static_cast<GLint>((*registers)[1]),
                                  static_cast<GLint>((*registers)[2]),
                                  static_cast<GLint>((*registers)[3]),
                                  static_cast<GLint>((*registers)[4]));
                (*registers)[0] = 0;
                return CheckGlCall("glVertexAttribI4i", dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glVertexAttribI4ui",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                if (!gate("glVertexAttribI4ui", dispatch_error)) return false;
                glVertexAttribI4ui(static_cast<GLuint>((*registers)[0]),
                                   static_cast<GLuint>((*registers)[1]),
                                   static_cast<GLuint>((*registers)[2]),
                                   static_cast<GLuint>((*registers)[3]),
                                   static_cast<GLuint>((*registers)[4]));
                (*registers)[0] = 0;
                return CheckGlCall("glVertexAttribI4ui", dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glVertexAttribI4iv",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                const GLuint index = static_cast<GLuint>((*registers)[0]);
                const std::uint64_t values = (*registers)[1];
                (*registers)[0] = 0;
                GLint host_values[4] = {0, 0, 0, 0};
                if (!memory_->Read(values, host_values,
                                   sizeof(host_values))) {
                    SetError(dispatch_error,
                             "glVertexAttribI4iv values are unreadable");
                    return false;
                }
                if (!gate("glVertexAttribI4iv", dispatch_error)) return false;
                glVertexAttribI4iv(index, host_values);
                return CheckGlCall("glVertexAttribI4iv", dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glVertexAttribI4uiv",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                const GLuint index = static_cast<GLuint>((*registers)[0]);
                const std::uint64_t values = (*registers)[1];
                (*registers)[0] = 0;
                GLuint host_values[4] = {0, 0, 0, 0};
                if (!memory_->Read(values, host_values,
                                   sizeof(host_values))) {
                    SetError(dispatch_error,
                             "glVertexAttribI4uiv values are unreadable");
                    return false;
                }
                if (!gate("glVertexAttribI4uiv", dispatch_error))
                    return false;
                glVertexAttribI4uiv(index, host_values);
                return CheckGlCall("glVertexAttribI4uiv", dispatch_error);
            },
            error))
        return false;
    // Framebuffer completeness paths.
    const auto blit = [this,gate,read_stack_arg](
            Aarch64ImportRegistry::Registers* registers,std::string* dispatch_error) {
        std::array<GLint,8> rect{};
        for (std::size_t i=0;i<rect.size();++i) rect[i]=static_cast<GLint>((*registers)[i]);
        (*registers)[0]=0;
        std::uint64_t mask=0,filter=0;
        if (!read_stack_arg(registers,0,&mask) || !read_stack_arg(registers,1,&filter)) {
            SetError(dispatch_error,"glBlitFramebuffer stack arguments are unreadable");
            return false;
        }
        if (!gate("glBlitFramebuffer",dispatch_error)) return false;
        using Fn=void(APIENTRY*)(GLint,GLint,GLint,GLint,GLint,GLint,GLint,GLint,GLbitfield,GLenum);
        Fn fn = HasCoreBufferMapping() ? glBlitFramebuffer : nullptr;
        if (!fn) {
            // ES2 supports split targets only where a framebuffer-blit
            // extension actually exists, such as ANGLE or NVIDIA.
            const auto* raw=glGetString(GL_EXTENSIONS);
            if (raw) {
                const std::string extensions=std::string(" ")+reinterpret_cast<const char*>(raw)+" ";
                if (extensions.find(" GL_ANGLE_framebuffer_blit ")!=std::string::npos)
                    fn=reinterpret_cast<Fn>(eglGetProcAddress("glBlitFramebufferANGLE"));
                else if (extensions.find(" GL_NV_framebuffer_blit ")!=std::string::npos)
                    fn=reinterpret_cast<Fn>(eglGetProcAddress("glBlitFramebufferNV"));
            }
        }
        if (!fn) {
            LatchInvalidOperationError();
            return true;
        }
        fn(rect[0],rect[1],rect[2],rect[3],rect[4],rect[5],rect[6],rect[7],
           static_cast<GLbitfield>(mask),static_cast<GLenum>(filter));
        const auto e=glGetError();
        LatchGuestGlError(e);
        return true;
    };
    for (const char* name: {"glBlitFramebuffer","glBlitFramebufferANGLE","glBlitFramebufferNV"}) {
        if (!registry->Register(name,blit,error)) return false;
    }
    if (!registry->Register(
            "glInvalidateFramebuffer",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                const GLenum target = static_cast<GLenum>((*registers)[0]);
                const GLsizei count = static_cast<GLsizei>((*registers)[1]);
                const std::uint64_t attachments = (*registers)[2];
                (*registers)[0] = 0;
                if (count < 0 || count > 16) {
                    LatchInvalidValueError();
                    return true;
                }
                std::vector<GLenum> host_attachments(
                    static_cast<size_t>(count));
                if (count != 0 &&
                    !memory_->Read(attachments, host_attachments.data(),
                                   host_attachments.size() *
                                       sizeof(GLenum))) {
                    SetError(dispatch_error,
                             "glInvalidateFramebuffer list is unreadable");
                    return false;
                }
                if (!gate("glInvalidateFramebuffer", dispatch_error))
                    return false;
                if(LogicalWindowBound(target))for(auto& a:host_attachments){if(a==0x1800)a=GL_COLOR_ATTACHMENT0;else if(a==0x1801)a=GL_DEPTH_ATTACHMENT;else if(a==0x1802)a=GL_STENCIL_ATTACHMENT;else {LatchGuestGlError(GL_INVALID_ENUM);return true;}}
                glInvalidateFramebuffer(target, count,
                                        host_attachments.data());
                const GLenum inv_error = glGetError();
                LatchGuestGlError(inv_error);
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glInvalidateSubFramebuffer",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                const GLenum target = static_cast<GLenum>((*registers)[0]);
                const GLsizei count = static_cast<GLsizei>((*registers)[1]);
                const std::uint64_t attachments = (*registers)[2];
                const GLint x = static_cast<GLint>((*registers)[3]);
                const GLint y = static_cast<GLint>((*registers)[4]);
                const GLsizei width = static_cast<GLsizei>((*registers)[5]);
                const GLsizei height = static_cast<GLsizei>((*registers)[6]);
                (*registers)[0] = 0;
                if (count < 0 || count > 16) {
                    LatchInvalidValueError();
                    return true;
                }
                std::vector<GLenum> host_attachments(
                    static_cast<size_t>(count));
                if (count != 0 &&
                    !memory_->Read(attachments, host_attachments.data(),
                                   host_attachments.size() *
                                       sizeof(GLenum))) {
                    SetError(dispatch_error,
                             "glInvalidateSubFramebuffer list is unreadable");
                    return false;
                }
                if (!gate("glInvalidateSubFramebuffer", dispatch_error))
                    return false;
                if(LogicalWindowBound(target))for(auto& a:host_attachments){if(a==0x1800)a=GL_COLOR_ATTACHMENT0;else if(a==0x1801)a=GL_DEPTH_ATTACHMENT;else if(a==0x1802)a=GL_STENCIL_ATTACHMENT;else {LatchGuestGlError(GL_INVALID_ENUM);return true;}}
                glInvalidateSubFramebuffer(target, count,
                                           host_attachments.data(), x, y,
                                           width, height);
                const GLenum inv_error = glGetError();
                LatchGuestGlError(inv_error);
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glTexImage3D",
            [this, gate, read_stack_arg](
                Aarch64ImportRegistry::Registers* registers,
                std::string* dispatch_error) {
                const GLenum target = static_cast<GLenum>((*registers)[0]);
                const GLint level = static_cast<GLint>((*registers)[1]);
                const GLint internal_format =
                    static_cast<GLint>((*registers)[2]);
                const GLsizei width = static_cast<GLsizei>((*registers)[3]);
                const GLsizei height = static_cast<GLsizei>((*registers)[4]);
                const GLsizei depth = static_cast<GLsizei>((*registers)[5]);
                const GLint border = static_cast<GLint>((*registers)[6]);
                const GLenum format = static_cast<GLenum>((*registers)[7]);
                std::uint64_t type = 0;
                std::uint64_t pixels = 0;
                (*registers)[0] = 0;
                if (!read_stack_arg(registers, 0, &type) ||
                    !read_stack_arg(registers, 1, &pixels)) {
                    SetError(dispatch_error,
                             "glTexImage3D stack arguments are unreadable");
                    return false;
                }
                if (!gate("glTexImage3D", dispatch_error)) return false;
                const ArmrUnpack3dV1 shape{width,height,depth,
                    static_cast<GLenum>(format),static_cast<GLenum>(type),4,0,0,0,0,0};
                std::uint32_t operation_error=0;
                const auto status=RunTextureUpload(memory_,shape,true,true,pixels,
                    operation_error,[&](const void* ptr,const std::uint8_t*,std::size_t,bool){
                        glTexImage3D(target,level,internal_format,width,height,depth,border,format,static_cast<GLenum>(type),ptr);
                        return glGetError();
                    });
                const bool ok=FinishTextureUpload("glTexImage3D",status,operation_error,dispatch_error);
                LatchGuestGlError(operation_error);
                return ok;
            },
            error))
        return false;
    if (!registry->Register(
            "glTexSubImage3D",
            [this, gate, read_stack_arg](
                Aarch64ImportRegistry::Registers* registers,
                std::string* dispatch_error) {
                const GLenum target = static_cast<GLenum>((*registers)[0]);
                const GLint level = static_cast<GLint>((*registers)[1]);
                const GLint x = static_cast<GLint>((*registers)[2]);
                const GLint y = static_cast<GLint>((*registers)[3]);
                const GLint z = static_cast<GLint>((*registers)[4]);
                const GLsizei width = static_cast<GLsizei>((*registers)[5]);
                const GLsizei height = static_cast<GLsizei>((*registers)[6]);
                const GLsizei depth = static_cast<GLsizei>((*registers)[7]);
                std::uint64_t format = 0;
                std::uint64_t type = 0;
                std::uint64_t pixels = 0;
                (*registers)[0] = 0;
                if (!read_stack_arg(registers, 0, &format) ||
                    !read_stack_arg(registers, 1, &type) ||
                    !read_stack_arg(registers, 2, &pixels)) {
                    SetError(dispatch_error,
                             "glTexSubImage3D stack arguments are "
                             "unreadable");
                    return false;
                }
                if (!gate("glTexSubImage3D", dispatch_error)) return false;
                const ArmrUnpack3dV1 shape{width,height,depth,
                    static_cast<GLenum>(format),static_cast<GLenum>(type),4,0,0,0,0,0};
                std::uint32_t operation_error=0;
                const auto status=RunTextureUpload(memory_,shape,true,false,pixels,
                    operation_error,[&](const void* ptr,const std::uint8_t*,std::size_t,bool){
                        glTexSubImage3D(target,level,x,y,z,width,height,depth,static_cast<GLenum>(format),static_cast<GLenum>(type),ptr);
                        return glGetError();
                    });
                const bool ok=FinishTextureUpload("glTexSubImage3D",status,operation_error,dispatch_error);
                LatchGuestGlError(operation_error);
                return ok;
            },
            error))
        return false;
    if (!registry->Register(
            "glCopyTexSubImage3D",
            [this, gate, read_stack_arg](
                Aarch64ImportRegistry::Registers* registers,
                std::string* dispatch_error) {
                std::uint64_t height = 0;
                (*registers)[0] = 0;
                if (!read_stack_arg(registers, 0, &height)) {
                    SetError(dispatch_error,
                             "glCopyTexSubImage3D stack argument is "
                             "unreadable");
                    return false;
                }
                if (!gate("glCopyTexSubImage3D", dispatch_error))
                    return false;
                glCopyTexSubImage3D(static_cast<GLenum>((*registers)[0]),
                                    static_cast<GLint>((*registers)[1]),
                                    static_cast<GLint>((*registers)[2]),
                                    static_cast<GLint>((*registers)[3]),
                                    static_cast<GLint>((*registers)[4]),
                                    static_cast<GLint>((*registers)[5]),
                                    static_cast<GLint>((*registers)[6]),
                                    static_cast<GLsizei>((*registers)[7]),
                                    static_cast<GLsizei>(height));
                return CheckGlCall("glCopyTexSubImage3D", dispatch_error);
            },
            error))
        return false;
    const ArmrSyncWrite sync_write=[](void* ctx,std::uint64_t a,const void* d,std::size_t n)
            noexcept -> std::int32_t {
        try{auto* m=static_cast<NativeGles*>(ctx)->memory_;return d?m->Write(a,d,n):m->IsWritableRange(a,n);}catch(...){return 0;}
    };
    for(std::uint32_t op=0;const char* name=armr_sync_name_v1(op);++op) {
        if(!registry->Register(name,[this,gate,op,name,sync_write](
                Registers* r,std::string* dispatch_error) {
            std::uint64_t args[5]{};std::copy_n(r->general.begin(),5,args);
            (*r)[0]=op==1?0x911d /*GL_WAIT_FAILED*/:0;
            if(!gate(name,dispatch_error))return false;
            if(!HasGlesCoreMinor('0')||!eglGetProcAddress(name)) {
                LatchInvalidOperationError();return true;
            }
            std::lock_guard lock(sync_mutex_);
            std::uint64_t result=0;
            const auto status=armr_sync_dispatch_v1(sync_objects_.get(),op,&args,&result,this,
                IssueSyncDriver,sync_write);
            if(status==ARMR_SYNC_BAD_MEMORY) {
                SetError(dispatch_error,std::string(name)+" guest fence query output is invalid");return false;
            }
            LatchGuestGlError(status);(*r)[0]=result;return true;
        },error))return false;
    }
    // Uniform-block plumbing for the ES3 constant-buffer path.
    if (!registry->Register(
            "glGetUniformBlockIndex",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                const GLuint program = static_cast<GLuint>((*registers)[0]);
                const std::uint64_t name = (*registers)[1];
                (*registers)[0] = 0xffffffffU;
                if (!gate("glGetUniformBlockIndex", dispatch_error))
                    return false;
                std::uint64_t name_length = 0;
                if (!memory_->BoundedStringLength(name, 4096, &name_length,
                                                  dispatch_error))
                    return false;
                std::string host_name(
                    static_cast<std::size_t>(name_length), '\0');
                if (name_length != 0 &&
                    !memory_->Read(name, host_name.data(),
                                   host_name.size())) {
                    SetError(dispatch_error,
                             "glGetUniformBlockIndex name is unreadable");
                    return false;
                }
                (*registers)[0] =
                    glGetUniformBlockIndex(program, host_name.c_str());
                (void)glGetError();
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glUniformBlockBinding",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                if (!gate("glUniformBlockBinding", dispatch_error))
                    return false;
                glUniformBlockBinding(static_cast<GLuint>((*registers)[0]),
                                      static_cast<GLuint>((*registers)[1]),
                                      static_cast<GLuint>((*registers)[2]));
                (*registers)[0] = 0;
                return CheckGlCall("glUniformBlockBinding", dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glGetUniformIndices",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                const GLuint program = static_cast<GLuint>((*registers)[0]);
                const GLsizei count = static_cast<GLsizei>((*registers)[1]);
                const std::uint64_t names = (*registers)[2];
                const std::uint64_t indices_out = (*registers)[3];
                (*registers)[0] = 0;
                if (!gate("glGetUniformIndices", dispatch_error)) return false;
                if (count < 0 || count > 256 ||
                    (count != 0 && (names == 0 || indices_out == 0))) {
                    LatchInvalidValueError();
                    return true;
                }
                std::vector<std::uint64_t> name_addresses(
                    static_cast<std::size_t>(count));
                if (count != 0 &&
                    !memory_->Read(names, name_addresses.data(),
                                   name_addresses.size() * 8)) {
                    SetError(dispatch_error,
                             "glGetUniformIndices name list is unreadable");
                    return false;
                }
                std::vector<std::string> strings;
                std::vector<const GLchar*> pointers;
                strings.reserve(static_cast<std::size_t>(count));
                for (const std::uint64_t address : name_addresses) {
                    std::uint64_t name_length = 0;
                    if (!memory_->BoundedStringLength(address, 4096,
                                                      &name_length,
                                                      dispatch_error))
                        return false;
                    std::string value(static_cast<std::size_t>(name_length),
                                      '\0');
                    if (name_length != 0 &&
                        !memory_->Read(address, value.data(), value.size())) {
                        SetError(dispatch_error,
                                 "glGetUniformIndices name is unreadable");
                        return false;
                    }
                    strings.push_back(std::move(value));
                }
                for (const std::string& value : strings)
                    pointers.push_back(value.c_str());
                std::vector<GLuint> indices(static_cast<std::size_t>(count),
                                            0);
                if (count != 0)
                    glGetUniformIndices(program, count, pointers.data(),
                                        indices.data());
                const GLenum query_error = glGetError();
                if (query_error != GL_NO_ERROR) {
                    LatchGuestGlError(query_error);
                    return true;
                }
                if (count != 0 &&
                    !memory_->Write(indices_out, indices.data(),
                                    indices.size() * sizeof(GLuint))) {
                    SetError(dispatch_error,
                             "glGetUniformIndices output is unwritable");
                    return false;
                }
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glGetActiveUniformsiv",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                const GLuint program = static_cast<GLuint>((*registers)[0]);
                const GLsizei count = static_cast<GLsizei>((*registers)[1]);
                const std::uint64_t indices = (*registers)[2];
                const GLenum pname = static_cast<GLenum>((*registers)[3]);
                const std::uint64_t output = (*registers)[4];
                (*registers)[0] = 0;
                if (!gate("glGetActiveUniformsiv", dispatch_error))
                    return false;
                if (count < 0 || count > 4096 ||
                    (count != 0 && (indices == 0 || output == 0))) {
                    LatchInvalidValueError();
                    return true;
                }
                std::vector<GLuint> host_indices(
                    static_cast<std::size_t>(count));
                if (count != 0 &&
                    !memory_->Read(indices, host_indices.data(),
                                   host_indices.size() * sizeof(GLuint))) {
                    SetError(dispatch_error,
                             "glGetActiveUniformsiv indices are unreadable");
                    return false;
                }
                std::vector<GLint> values(static_cast<std::size_t>(count),
                                          0);
                if (count != 0)
                    glGetActiveUniformsiv(program, count, host_indices.data(),
                                          pname, values.data());
                const GLenum query_error = glGetError();
                if (query_error != GL_NO_ERROR) {
                    LatchGuestGlError(query_error);
                    return true;
                }
                if (count != 0 &&
                    !memory_->Write(output, values.data(),
                                    values.size() * sizeof(GLint))) {
                    SetError(dispatch_error,
                             "glGetActiveUniformsiv output is unwritable");
                    return false;
                }
                return true;
            },
            error))
        return false;
    // Rust owns the guest shared names and exact typed parameter extents.
    // Actual GL determines context-local bindings, filter behavior and errors.
    const ArmrSamplerDriverFn sampler_driver =
        [](std::uint32_t op,const std::uint32_t* a,void* data) noexcept -> std::uint32_t {
            const char* name=armr_sampler_name_v1(op);
            const auto proc=name?eglGetProcAddress(name):nullptr;
            if (!proc) return GL_INVALID_OPERATION;
            switch(op) {
                case ARMR_SAMPLER_GEN:{
                    using Fn=void(APIENTRY*)(GLsizei,GLuint*);
                    reinterpret_cast<Fn>(proc)(static_cast<GLsizei>(a[0]),static_cast<GLuint*>(data));break;
                }
                case ARMR_SAMPLER_DELETE:{
                    using Fn=void(APIENTRY*)(GLsizei,const GLuint*);
                    reinterpret_cast<Fn>(proc)(static_cast<GLsizei>(a[0]),static_cast<const GLuint*>(data));break;
                }
                case ARMR_SAMPLER_BIND:{
                    using Fn=void(APIENTRY*)(GLuint,GLuint);
                    reinterpret_cast<Fn>(proc)(a[0],a[1]);break;
                }
                case ARMR_SAMPLER_IS:{
                    using Fn=GLboolean(APIENTRY*)(GLuint);
                    *static_cast<GLuint*>(data)=reinterpret_cast<Fn>(proc)(a[0])!=GL_FALSE;break;
                }
                case ARMR_SAMPLER_I:{
                    using Fn=void(APIENTRY*)(GLuint,GLenum,GLint);
                    reinterpret_cast<Fn>(proc)(a[0],a[1],std::bit_cast<GLint>(*static_cast<const std::uint32_t*>(data)));break;
                }
                case ARMR_SAMPLER_F:{
                    using Fn=void(APIENTRY*)(GLuint,GLenum,GLfloat);
                    reinterpret_cast<Fn>(proc)(a[0],a[1],std::bit_cast<GLfloat>(*static_cast<const std::uint32_t*>(data)));break;
                }
                case ARMR_SAMPLER_IV:
                case ARMR_SAMPLER_IIV:{
                    using Fn=void(APIENTRY*)(GLuint,GLenum,const GLint*);
                    reinterpret_cast<Fn>(proc)(a[0],a[1],static_cast<const GLint*>(data));break;
                }
                case ARMR_SAMPLER_FV:{
                    using Fn=void(APIENTRY*)(GLuint,GLenum,const GLfloat*);
                    reinterpret_cast<Fn>(proc)(a[0],a[1],static_cast<const GLfloat*>(data));break;
                }
                case ARMR_SAMPLER_IUIV:{
                    using Fn=void(APIENTRY*)(GLuint,GLenum,const GLuint*);
                    reinterpret_cast<Fn>(proc)(a[0],a[1],static_cast<const GLuint*>(data));break;
                }
                case ARMR_SAMPLER_GET_IV:
                case ARMR_SAMPLER_GET_IIV:{
                    using Fn=void(APIENTRY*)(GLuint,GLenum,GLint*);
                    reinterpret_cast<Fn>(proc)(a[0],a[1],static_cast<GLint*>(data));break;
                }
                case ARMR_SAMPLER_GET_FV:{
                    using Fn=void(APIENTRY*)(GLuint,GLenum,GLfloat*);
                    reinterpret_cast<Fn>(proc)(a[0],a[1],static_cast<GLfloat*>(data));break;
                }
                case ARMR_SAMPLER_GET_IUIV:{
                    using Fn=void(APIENTRY*)(GLuint,GLenum,GLuint*);
                    reinterpret_cast<Fn>(proc)(a[0],a[1],static_cast<GLuint*>(data));break;
                }
                default:return GL_INVALID_ENUM;
            }
            return glGetError();
        };
    const ArmrSamplerReadFn sampler_read=[](void* c,std::uint64_t a,void* d,std::size_t n)
            noexcept -> std::int32_t {
        try{return static_cast<GuestAddressSpace*>(c)->Read(a,d,n);}
        catch(...){return 0;}
    };
    const ArmrSamplerWriteFn sampler_write=[](void* c,std::uint64_t a,const void* d,std::size_t n)
            noexcept -> std::int32_t {
        auto* memory=static_cast<GuestAddressSpace*>(c);
        try{return d?memory->Write(a,d,n):memory->IsWritableRange(a,n);}
        catch(...){return 0;}
    };
    for(std::uint32_t op=0;const char* name=armr_sampler_name_v1(op);++op) {
        if (!registry->Register(name,
                [this,gate,op,name,sampler_driver,sampler_read,sampler_write](
                    Aarch64ImportRegistry::Registers* r,std::string* dispatch_error) {
                    std::array<std::uint64_t,3> args{};
                    std::copy_n(r->general.begin(),args.size(),args.begin());
                    const auto v0=r->vector[0][0];
                    (*r)[0]=0;
                    if(!gate(name,dispatch_error))return false;
                    if(!HasSamplerCore(op) || !eglGetProcAddress(name)) {
                        LatchInvalidOperationError();
                        return true;
                    }
                    std::lock_guard lock(sampler_mutex_);
                    std::uint64_t result=0;
                    const auto status=armr_sampler_dispatch_v1(samplers_.get(),op,args.data(),v0,
                        &result,memory_,sampler_driver,sampler_read,sampler_write);
                    if(status==ARMR_SAMPLER_BAD_MEMORY) {
                        SetError(dispatch_error,std::string(name)+" guest sampler memory is invalid");
                        return false;
                    }
                    LatchGuestGlError(status);
                    (*r)[0]=result;
                    return true;
                },error))return false;
    }
    // Exact indexed draw-buffer state and clear families. Rust owns value
    // extents and AAPCS64 widths; the current driver owns actual state.
    const ArmrDrawDriver draw_buffer_driver=[](std::uint32_t op,const std::uint32_t* a,
            const std::uint32_t* data,std::uint32_t* result) noexcept -> std::uint32_t {
        const char* name=armr_draw_buffer_name_v1(op);
        auto proc=name?eglGetProcAddress(name):nullptr;
        if(!proc)return GL_INVALID_OPERATION;
        switch(op) {
            case ARMR_DRAW_COLOR_MASK:{
                using Fn=void(APIENTRY*)(GLuint,GLboolean,GLboolean,GLboolean,GLboolean);
                reinterpret_cast<Fn>(proc)(a[0], static_cast<GLboolean>(a[1]),
                    static_cast<GLboolean>(a[2]), static_cast<GLboolean>(a[3]),
                    static_cast<GLboolean>(a[4]));break;
            }
            case ARMR_DRAW_ENABLE:case ARMR_DRAW_DISABLE:{
                using Fn=void(APIENTRY*)(GLenum,GLuint);
                reinterpret_cast<Fn>(proc)(a[0],a[1]);break;
            }
            case ARMR_DRAW_IS_ENABLED:{
                using Fn=GLboolean(APIENTRY*)(GLenum,GLuint);
                *result=reinterpret_cast<Fn>(proc)(a[0],a[1])!=GL_FALSE;break;
            }
            case ARMR_DRAW_EQUATION:{
                using Fn=void(APIENTRY*)(GLuint,GLenum);
                reinterpret_cast<Fn>(proc)(a[0],a[1]);break;
            }
            case ARMR_DRAW_EQUATION_SEPARATE:case ARMR_DRAW_FUNC:{
                using Fn=void(APIENTRY*)(GLuint,GLenum,GLenum);
                reinterpret_cast<Fn>(proc)(a[0],a[1],a[2]);break;
            }
            case ARMR_DRAW_FUNC_SEPARATE:{
                using Fn=void(APIENTRY*)(GLuint,GLenum,GLenum,GLenum,GLenum);
                reinterpret_cast<Fn>(proc)(a[0],a[1],a[2],a[3],a[4]);break;
            }
            case ARMR_DRAW_CLEAR_F:{
                using Fn=void(APIENTRY*)(GLenum,GLint,const GLfloat*);
                std::array<GLfloat,4> words{};
                std::memcpy(words.data(),data,sizeof(words));
                reinterpret_cast<Fn>(proc)(a[0],std::bit_cast<GLint>(a[1]),words.data());break;
            }
            case ARMR_DRAW_CLEAR_I:{
                using Fn=void(APIENTRY*)(GLenum,GLint,const GLint*);
                std::array<GLint,4> words{};
                std::memcpy(words.data(),data,sizeof(words));
                reinterpret_cast<Fn>(proc)(a[0],std::bit_cast<GLint>(a[1]),words.data());break;
            }
            case ARMR_DRAW_CLEAR_UI:{
                using Fn=void(APIENTRY*)(GLenum,GLint,const GLuint*);
                std::array<GLuint,4> words{};
                std::memcpy(words.data(),data,sizeof(words));
                reinterpret_cast<Fn>(proc)(a[0],std::bit_cast<GLint>(a[1]),words.data());break;
            }
            case ARMR_DRAW_CLEAR_FI:{
                using Fn=void(APIENTRY*)(GLenum,GLint,GLfloat,GLint);
                reinterpret_cast<Fn>(proc)(a[0],std::bit_cast<GLint>(a[1]),
                    std::bit_cast<GLfloat>(data[0]),std::bit_cast<GLint>(data[1]));break;
            }
            case ARMR_DRAW_BUFFERS:{
                using Fn=void(APIENTRY*)(GLsizei,const GLenum*);
                if(LogicalWindowBound(0x8ca9)){
                    if(!a[0]){reinterpret_cast<Fn>(proc)(0,nullptr);break;}
                    if(a[0]!=1 || (data[0]!=GL_BACK&&data[0]!=GL_NONE))return GL_INVALID_OPERATION;
                    const GLenum b=data[0]==GL_BACK?GL_COLOR_ATTACHMENT0:GL_NONE;
                    reinterpret_cast<Fn>(proc)(1,&b);
                }else reinterpret_cast<Fn>(proc)(static_cast<GLsizei>(a[0]),a[0]?data:nullptr);break;
            }
            case ARMR_DRAW_READ_BUFFER:{
                using Fn=void(APIENTRY*)(GLenum);GLenum b=a[0];
                if(LogicalWindowBound(0x8ca8)){if(b!=GL_BACK&&b!=GL_NONE)return GL_INVALID_OPERATION;if(b==GL_BACK)b=GL_COLOR_ATTACHMENT0;}
                reinterpret_cast<Fn>(proc)(b);break;
            }
            default:return GL_INVALID_ENUM;
        }
        return glGetError();
    };
    for(std::uint32_t op=0;const char* name=armr_draw_buffer_name_v1(op);++op) {
        if(!registry->Register(name,[this,gate,op,name,draw_buffer_driver,sampler_read](
            Registers* r,std::string* dispatch_error) {
            std::array<std::uint64_t,5> args{};
            std::copy_n(r->general.begin(),args.size(),args.begin());
            const auto v0=r->vector[0][0];(*r)[0]=0;
            if(!gate(name,dispatch_error))return false;
            if(!HasDrawBufferCore(op)||!eglGetProcAddress(name)) {
                LatchInvalidOperationError();return true;
            }
            GLint max=0;glGetIntegerv(0x8824 /* GL_MAX_DRAW_BUFFERS */, &max);
            const auto query_error=glGetError();
            if(query_error!=GL_NO_ERROR||max<1){
                LatchGuestGlError(query_error?query_error:GL_INVALID_OPERATION);return true;
            }
            std::uint64_t result=0;
            const auto status=armr_draw_buffer_dispatch_v1(op,args.data(),v0,
                static_cast<std::uint32_t>(max),&result,memory_,sampler_read,draw_buffer_driver);
            if(status==ARMR_DRAW_BAD_MEMORY) {
                SetError(dispatch_error,std::string(name)+" guest draw-buffer/clear value is unreadable");return false;
            }
            LatchGuestGlError(status);(*r)[0]=result;return true;
        },error))return false;
    }
    // Remaining ES3 queries.
    if (!registry->Register(
            "glGetFragDataLocation",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                const GLuint program = static_cast<GLuint>((*registers)[0]);
                const std::uint64_t name = (*registers)[1];
                (*registers)[0] = static_cast<std::uint64_t>(-1);
                if (!gate("glGetFragDataLocation", dispatch_error))
                    return false;
                std::uint64_t name_length = 0;
                if (!memory_->BoundedStringLength(name, 4096, &name_length,
                                                  dispatch_error))
                    return false;
                std::string host_name(static_cast<std::size_t>(name_length),
                                      '\0');
                if (name_length != 0 &&
                    !memory_->Read(name, host_name.data(),
                                   host_name.size())) {
                    SetError(dispatch_error,
                             "glGetFragDataLocation name is unreadable");
                    return false;
                }
                const GLint location =
                    glGetFragDataLocation(program, host_name.c_str());
                (void)glGetError();
                (*registers)[0] = static_cast<std::uint64_t>(
                    static_cast<std::int64_t>(location));
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glGetTexLevelParameteriv",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                const GLenum target = static_cast<GLenum>((*registers)[0]);
                const GLint level = static_cast<GLint>((*registers)[1]);
                const GLenum pname = static_cast<GLenum>((*registers)[2]);
                const std::uint64_t output = (*registers)[3];
                (*registers)[0] = 0;
                if (!gate("glGetTexLevelParameteriv", dispatch_error))
                    return false;
                GLint params[4] = {0, 0, 0, 0};
                glGetTexLevelParameteriv(target, level, pname, params);
                const GLenum query_error = glGetError();
                if (query_error != GL_NO_ERROR) {
                    LatchGuestGlError(query_error);
                    return true;
                }
                if (output != 0 &&
                    !memory_->Write(output, params, sizeof(params))) {
                    SetError(dispatch_error,
                             "glGetTexLevelParameteriv output is "
                             "unwritable");
                    return false;
                }
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glGetTexLevelParameterfv",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                const GLenum target = static_cast<GLenum>((*registers)[0]);
                const GLint level = static_cast<GLint>((*registers)[1]);
                const GLenum pname = static_cast<GLenum>((*registers)[2]);
                const std::uint64_t output = (*registers)[3];
                (*registers)[0] = 0;
                if (!gate("glGetTexLevelParameterfv", dispatch_error))
                    return false;
                GLfloat params[4] = {0, 0, 0, 0};
                glGetTexLevelParameterfv(target, level, pname, params);
                const GLenum query_error = glGetError();
                if (query_error != GL_NO_ERROR) {
                    LatchGuestGlError(query_error);
                    return true;
                }
                if (output != 0 &&
                    !memory_->Write(output, params, sizeof(params))) {
                    SetError(dispatch_error,
                             "glGetTexLevelParameterfv output is "
                             "unwritable");
                    return false;
                }
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glGetInternalformativ",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                const GLenum target = static_cast<GLenum>((*registers)[0]);
                const GLenum internal_format =
                    static_cast<GLenum>((*registers)[1]);
                const GLenum pname = static_cast<GLenum>((*registers)[2]);
                const GLsizei count = static_cast<GLsizei>((*registers)[3]);
                const std::uint64_t output = (*registers)[4];
                (*registers)[0] = 0;
                if (!gate("glGetInternalformativ", dispatch_error))
                    return false;
                if (count < 0 || count > 64) {
                    LatchInvalidValueError();
                    return true;
                }
                std::vector<GLint> params(static_cast<std::size_t>(
                                              count == 0 ? 1 : count),
                                          0);
                if (count != 0)
                    glGetInternalformativ(target, internal_format, pname,
                                          count, params.data());
                const GLenum query_error = glGetError();
                if (query_error != GL_NO_ERROR) {
                    LatchGuestGlError(query_error);
                    return true;
                }
                if (output != 0 && count != 0 &&
                    !memory_->Write(output, params.data(),
                                    params.size() * sizeof(GLint))) {
                    SetError(dispatch_error,
                             "glGetInternalformativ output is unwritable");
                    return false;
                }
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glProgramParameteri",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                if (!gate("glProgramParameteri", dispatch_error))
                    return false;
                const auto program=static_cast<GLuint>((*registers)[0]);
                const auto pname=static_cast<GLenum>((*registers)[1]);
                const auto value=static_cast<GLint>((*registers)[2]);(*registers)[0]=0;
                if (!program||!OwnsProgram(program)){LatchInvalidValueError();return true;}
                if (pname==0x8258 /*GL_PROGRAM_SEPARABLE*/&&!HasGles31()){
                    LatchGuestGlError(GL_INVALID_ENUM);return true;
                }
                glProgramParameteri(program,pname,value);
                LatchGuestGlError(glGetError());return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glGetProgramBinary",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                const GLuint program = static_cast<GLuint>((*registers)[0]);
                const GLsizei buf_size = static_cast<GLsizei>((*registers)[1]);
                const std::uint64_t length_out = (*registers)[2];
                const std::uint64_t format_out = (*registers)[3];
                const std::uint64_t binary_out = (*registers)[4];
                (*registers)[0] = 0;
                if (!gate("glGetProgramBinary", dispatch_error)) return false;
                if (buf_size < 0 || buf_size > 64 * 1024 * 1024) {
                    LatchInvalidValueError();
                    return true;
                }
                std::vector<std::uint8_t> binary(
                    static_cast<std::size_t>(buf_size == 0 ? 1 : buf_size));
                GLsizei written = 0;
                GLenum format = 0;
                glGetProgramBinary(program, buf_size, &written, &format,
                                   binary.data());
                const GLenum query_error = glGetError();
                if (query_error != GL_NO_ERROR) {
                    LatchGuestGlError(query_error);
                    return true;
                }
                if (length_out != 0 &&
                    !memory_->Write(length_out, &written, sizeof(written))) {
                    SetError(dispatch_error,
                             "glGetProgramBinary length is unwritable");
                    return false;
                }
                if (format_out != 0 &&
                    !memory_->Write(format_out, &format, sizeof(format))) {
                    SetError(dispatch_error,
                             "glGetProgramBinary format is unwritable");
                    return false;
                }
                if (binary_out != 0 && written > 0 &&
                    !memory_->Write(binary_out, binary.data(),
                                    static_cast<std::size_t>(written))) {
                    SetError(dispatch_error,
                             "glGetProgramBinary payload is unwritable");
                    return false;
                }
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glProgramBinary",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                const GLuint program = static_cast<GLuint>((*registers)[0]);
                const GLenum format = static_cast<GLenum>((*registers)[1]);
                const std::uint64_t binary = (*registers)[2];
                const GLsizei length = static_cast<GLsizei>((*registers)[3]);
                (*registers)[0] = 0;
                if (length < 0 || length > 64 * 1024 * 1024) {
                    LatchInvalidValueError();
                    return true;
                }
                std::vector<std::uint8_t> payload(
                    static_cast<std::size_t>(length));
                if (length != 0 &&
                    !memory_->Read(binary, payload.data(), payload.size())) {
                    SetError(dispatch_error,
                             "glProgramBinary payload is unreadable");
                    return false;
                }
                if (!gate("glProgramBinary", dispatch_error)) return false;
                glProgramBinary(program, format, payload.data(), length);
                return CheckGlCall("glProgramBinary", dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glTexBuffer",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                if (!gate("glTexBuffer", dispatch_error)) return false;
                glTexBuffer(static_cast<GLenum>((*registers)[0]),
                            static_cast<GLenum>((*registers)[1]),
                            static_cast<GLuint>((*registers)[2]));
                (*registers)[0] = 0;
                return CheckGlCall("glTexBuffer", dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glGetError",
            [this](Aarch64ImportRegistry::Registers* registers,
                   std::string*) {
                if (shutdown_ || eglGetCurrentContext() == EGL_NO_CONTEXT) {
                    (*registers)[0] = static_cast<std::uint64_t>(
                        GL_NO_ERROR);
                    return true;
                }
                HarvestGuestGlErrors();
                (*registers)[0]=TakeGuestGlError();
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glGetVertexAttribPointerv",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                const GLuint index = static_cast<GLuint>((*registers)[0]);
                const GLenum pname = static_cast<GLenum>((*registers)[1]);
                const std::uint64_t output = (*registers)[2];
                (*registers)[0] = 0;
                if (!gate("glGetVertexAttribPointerv", dispatch_error)) return false;
                // The driver validates index and pname. Never leak a host
                // staging address: the guest sees its own original token.
                void* native_pointer = nullptr;
                glGetVertexAttribPointerv(index, pname, &native_pointer);
                GLenum gl_error = glGetError();
                if (gl_error != GL_NO_ERROR) {
                    LatchGuestGlError(gl_error);
                    return true;
                }
                GLint binding = 0;
                glGetVertexAttribiv(index, GL_VERTEX_ATTRIB_ARRAY_BUFFER_BINDING, &binding);
                if (!CheckGlCall("vertex pointer buffer binding", dispatch_error)) return false;
                const auto ctx = CurrentVertexContext();
                ArmrVertexAttrib state{};
                std::uint64_t guest_pointer = 0;
                if (binding != 0) {
                    // Tagged by the driver as a byte offset into the VBO.
                    guest_pointer = reinterpret_cast<std::uintptr_t>(native_pointer);
                } else if (armr_vertex_table_get_v1(ctx->table, ctx->vao, index, &state)
                           && !state.buffer_offset) {
                    guest_pointer = state.pointer;
                }
                if (!output || !memory_->Write(output, &guest_pointer, sizeof(guest_pointer))) {
                    SetError(dispatch_error, "glGetVertexAttribPointerv output is unwritable");
                    return false;
                }
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glGetShaderSource",
            [this](Aarch64ImportRegistry::Registers* registers,std::string* dispatch_error) {
                const auto name=static_cast<GLuint>((*registers)[0]);
                const auto size=static_cast<GLsizei>((*registers)[1]);
                const auto length=(*registers)[2],text=(*registers)[3];
                (*registers)[0]=0;
                return GetShaderText(ShaderText::Source,name,size,length,text,dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glGetAttachedShaders",
            [this, gate](Aarch64ImportRegistry::Registers* r, std::string* error) {
                const GLuint program=static_cast<GLuint>((*r)[0]);
                const GLsizei cap=static_cast<GLsizei>((*r)[1]);
                const auto count_out=(*r)[2], names_out=(*r)[3]; (*r)[0]=0;
                if (!gate("glGetAttachedShaders",error)) return false;
                // Bind the reported count to the same attach/detach/delete state.
                std::lock_guard lock(shader_objects_mutex_);
                if (cap<0) {LatchInvalidValueError(); return true;}
                if (!OwnsProgram(program)) {
                    LatchGuestGlError(OwnsShader(program)?GL_INVALID_OPERATION:GL_INVALID_VALUE);return true;
                }
                GLint attached=0;
                if (cap) {
                    glGetProgramiv(program,GL_ATTACHED_SHADERS,&attached);
                    if (auto e=glGetError();e!=GL_NO_ERROR){LatchGuestGlError(e);return true;}
                }
                struct Ctx {NativeGles* self;GLuint program;GLenum error;};
                Ctx ctx{this,program,GL_NO_ERROR};
                auto status=armr_attached_shader_names_v1(cap,attached,count_out,names_out,&ctx,
                    [](void* p,std::uint64_t a,const void* src,std::size_t n) noexcept -> std::int32_t {
                        try {return static_cast<Ctx*>(p)->self->memory_->Write(a,src,n);} catch(...) {return 0;}
                    },
                    [](void* p,std::int32_t cap,std::uint32_t* names,std::int32_t* n) noexcept -> std::int32_t {
                        auto* c=static_cast<Ctx*>(p);glGetAttachedShaders(c->program,cap,n,names);
                        c->error=glGetError();return c->error==GL_NO_ERROR;
                    });
                if (ctx.error!=GL_NO_ERROR) {LatchGuestGlError(ctx.error);return true;}
                if(status!=ARMR_SRC_OK) {SetError(error,"glGetAttachedShaders could not publish checked guest data"); return false;}
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glGetShaderPrecisionFormat",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLenum shader_type =
                    static_cast<GLenum>((*registers)[0]);
                const GLenum precision_type =
                    static_cast<GLenum>((*registers)[1]);
                const std::uint64_t range_out = (*registers)[2];
                const std::uint64_t precision_out = (*registers)[3];
                (*registers)[0] = 0;
                GLint range[2] = {0, 0};
                GLint precision = 0;
                if (!gate("glGetShaderPrecisionFormat", dispatch_error))
                    return false;
                glGetShaderPrecisionFormat(shader_type, precision_type,
                                           range, &precision);
                if (!CheckGlCall("glGetShaderPrecisionFormat",
                                 dispatch_error))
                    return false;
                if (range_out != 0 &&
                    !memory_->Write(range_out, range, sizeof(range))) {
                    SetError(dispatch_error,
                             "glGetShaderPrecisionFormat range is unwritable");
                    return false;
                }
                if (precision_out != 0 &&
                    !memory_->Write(precision_out, &precision,
                                    sizeof(precision))) {
                    SetError(
                        dispatch_error,
                        "glGetShaderPrecisionFormat precision is unwritable");
                    return false;
                }
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glGetFramebufferAttachmentParameteriv",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLenum target = static_cast<GLenum>((*registers)[0]);
                const GLenum attachment =
                    static_cast<GLenum>((*registers)[1]);
                const GLenum pname = static_cast<GLenum>((*registers)[2]);
                const std::uint64_t output = (*registers)[3];
                (*registers)[0] = 0;
                GLint value = 0;
                if (!gate("glGetFramebufferAttachmentParameteriv",
                          dispatch_error))
                    return false;
                if(LogicalWindowBound(target)){
                    GLenum a=attachment==GL_BACK?GL_COLOR_ATTACHMENT0:attachment==0x1801?GL_DEPTH_ATTACHMENT:attachment==0x1802?GL_STENCIL_ATTACHMENT:0;
                    if(!a){LatchGuestGlError(GL_INVALID_ENUM);return true;}
                    if(pname==GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE)value=0x8218; // FRAMEBUFFER_DEFAULT
                    else if(pname==GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME){LatchGuestGlError(GL_INVALID_ENUM);return true;}
                    else glGetFramebufferAttachmentParameteriv(target,a,pname,&value);
                }else glGetFramebufferAttachmentParameteriv(target, attachment,pname,&value);
                if (!CheckGlCall("glGetFramebufferAttachmentParameteriv",
                                 dispatch_error))
                    return false;
                if (output != 0 &&
                    !memory_->Write(output, &value, sizeof(value))) {
                    SetError(
                        dispatch_error,
                        "glGetFramebufferAttachmentParameteriv is unwritable");
                    return false;
                }
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glGetRenderbufferParameteriv",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLenum target = static_cast<GLenum>((*registers)[0]);
                const GLenum pname = static_cast<GLenum>((*registers)[1]);
                const std::uint64_t output = (*registers)[2];
                (*registers)[0] = 0;
                GLint value = 0;
                if (!gate("glGetRenderbufferParameteriv", dispatch_error))
                    return false;
                glGetRenderbufferParameteriv(target, pname, &value);
                if (!CheckGlCall("glGetRenderbufferParameteriv",
                                 dispatch_error))
                    return false;
                if (output != 0 &&
                    !memory_->Write(output, &value, sizeof(value))) {
                    SetError(dispatch_error,
                             "glGetRenderbufferParameteriv is unwritable");
                    return false;
                }
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glIsEnabled",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLenum capability =
                    static_cast<GLenum>((*registers)[0]);
                if (!gate("glIsEnabled", dispatch_error)) {
                    (*registers)[0] = 0;
                    return false;
                }
                (*registers)[0] = glIsEnabled(capability);
                LatchGuestGlError(glGetError());
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glIsProgram",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLuint program = static_cast<GLuint>((*registers)[0]);
                if (!gate("glIsProgram", dispatch_error)) {
                    (*registers)[0] = 0;
                    return false;
                }
                (*registers)[0] = glIsProgram(program);
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glIsShader",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLuint shader = static_cast<GLuint>((*registers)[0]);
                if (!gate("glIsShader", dispatch_error)) {
                    (*registers)[0] = 0;
                    return false;
                }
                (*registers)[0] = glIsShader(shader);
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glIsFramebuffer",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLuint framebuffer =
                    static_cast<GLuint>((*registers)[0]);
                if (!gate("glIsFramebuffer", dispatch_error)) {
                    (*registers)[0] = 0;
                    return false;
                }
                (*registers)[0] = glIsFramebuffer(framebuffer);
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glIsRenderbuffer",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLuint renderbuffer =
                    static_cast<GLuint>((*registers)[0]);
                if (!gate("glIsRenderbuffer", dispatch_error)) {
                    (*registers)[0] = 0;
                    return false;
                }
                (*registers)[0] = glIsRenderbuffer(renderbuffer);
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glDrawArrays",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                         std::string* dispatch_error) {
                const GLenum mode = static_cast<GLenum>((*registers)[0]);
                const GLint first = static_cast<GLint>((*registers)[1]);
                const GLsizei count = static_cast<GLsizei>((*registers)[2]);
                (*registers)[0] = 0;
                if (!gate("glDrawArrays", dispatch_error)) return false;
                // With no array buffer bound the guest attribs carry
                // client-memory pointers: stage them like the DrawElements
                // path so the host draw reads real vertex data instead of
                // a stale buffer-bound attribute state.
                InactiveAttributeScope inactive_scope;
                if (count > 0 && HasEnabledClientVertices()) {
                    const auto program=CurrentVertexProgram();
                    if (first < 0 || !program || !OwnsProgram(program)) {
                        LatchInvalidOperationError();
                        ++draw_call_count_;
                        return true;
                    }
                    const std::uint64_t maximum_vertex =
                        static_cast<std::uint64_t>(first) +
                        static_cast<std::uint64_t>(count) - 1;
                    if (maximum_vertex >
                        std::numeric_limits<std::uint32_t>::max()) {
                        SetError(dispatch_error,
                                 "native GLES glDrawArrays vertex range is "
                                 "oversized");
                        return false;
                    }
                    if (!StageClientVertexAttributes(
                            program,static_cast<std::uint32_t>(maximum_vertex), 0,
                            dispatch_error, 1, &inactive_scope))
                        return false;
                }
                EnsureDrawableViewport();
                glDrawArrays(mode, first, count);
                inactive_scope.Restore();
                LatchDrawGlError("glDrawArrays");
                ++draw_call_count_;
                // Draw-state snapshot for the first draws and then sparsely:
                // target/viewport/program/texture plus a center-pixel
                // readback in the draw's own framebuffer, so a black present
                // can be attributed to the draw target or the draw content.
                if (TraceGuestGraphics() && (draw_call_count_ <= 10 || draw_call_count_ % 1000 == 0)) {
                    std::fprintf(stderr, "ARMR_DRAW_ARRAYS n=%zu mode=%x first=%d count=%d\n",
                                 draw_call_count_, static_cast<unsigned>(mode), first, count);
                }
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glFinish",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                (*registers)[0] = 0;
                if (!gate("glFinish", dispatch_error)) return false;
                glFinish();
                return CheckGlCall("glFinish", dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glFlush",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                (*registers)[0] = 0;
                if (!gate("glFlush", dispatch_error)) return false;
                glFlush();
                return CheckGlCall("glFlush", dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glReadPixels",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLint x = static_cast<GLint>((*registers)[0]);
                const GLint y = static_cast<GLint>((*registers)[1]);
                const GLsizei width = static_cast<GLsizei>((*registers)[2]);
                const GLsizei height = static_cast<GLsizei>((*registers)[3]);
                const GLenum format = static_cast<GLenum>((*registers)[4]);
                const GLenum type = static_cast<GLenum>((*registers)[5]);
                const std::uint64_t pixels = (*registers)[6];
                (*registers)[0] = 0;
                if (!gate("glReadPixels", dispatch_error)) return false;
                std::uint32_t operation_error=0;
                GLint buffer = 0;
                if (!PixelState(0x88ed, buffer, true, operation_error)) {
                    LatchGuestGlError(operation_error);
                    return true; // GL_PIXEL_PACK_BUFFER_BINDING
                }
                ArmrUnpack3dV1 shape{width, height, 1, format, type, 4, 0, 0, 0, 0, 0};
                if (!buffer &&
                    (!PixelState(GL_PACK_ALIGNMENT, shape.alignment, false, operation_error) ||
                     !PixelState(0x0d02, shape.row_length, true, operation_error) ||
                     !PixelState(0x0d03, shape.skip_rows, true, operation_error) ||
                     !PixelState(0x0d04, shape.skip_pixels, true, operation_error))) {
                    LatchGuestGlError(operation_error);
                    return true;
                }
                struct ReadCall { GLint x, y; GLsizei w, h; GLenum fmt, type;
                                  GuestAddressSpace* mem; };
                ReadCall call{x, y, width, height, format, type, memory_};
                const auto driver = [](void* ctx, std::uint8_t* host, std::uint64_t offset,
                                       std::uint32_t pbo) -> std::uint32_t {
                    const auto& c = *static_cast<ReadCall*>(ctx);
                    void* dst = pbo ? reinterpret_cast<void*>(static_cast<std::uintptr_t>(offset))
                                    : static_cast<void*>(host);
                    glReadPixels(c.x, c.y, c.w, c.h, c.fmt, c.type, dst);
                    return glGetError();
                };
                const auto guest = [](void* ctx, std::uint64_t addr, const std::uint8_t* src,
                                      std::size_t n) noexcept -> std::int32_t {
                    auto* mem = static_cast<ReadCall*>(ctx)->mem;
                    try {
                        // Use the regular memory API, including heap-watch diagnostics.
                        return src ? mem->Write(addr, src, n) : mem->IsWritableRange(addr, n);
                    } catch (...) { return 0; } // never unwind into the Rust ABI
                };
                const auto status = armr_gles_read_pixels_v1(shape, pixels, buffer != 0,
                                                             &call, driver, guest);
                if (status == ARMR_GLES_BAD_GUEST_MEMORY) {
                    SetError(dispatch_error, "glReadPixels output is unwritable");
                    return false;
                }
                LatchGuestGlError(status);
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glCopyTexImage2D",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLenum target = static_cast<GLenum>((*registers)[0]);
                const GLint level = static_cast<GLint>((*registers)[1]);
                const GLenum internal_format =
                    static_cast<GLenum>((*registers)[2]);
                const GLint x = static_cast<GLint>((*registers)[3]);
                const GLint y = static_cast<GLint>((*registers)[4]);
                const GLsizei width = static_cast<GLsizei>((*registers)[5]);
                const GLsizei height = static_cast<GLsizei>((*registers)[6]);
                const GLint border = static_cast<GLint>((*registers)[7]);
                (*registers)[0] = 0;
                if (!gate("glCopyTexImage2D", dispatch_error)) return false;
                std::lock_guard texture_lock(texture_mutex_);
                glCopyTexImage2D(target, level, internal_format, x, y, width,
                                 height, border);
                const auto e = glGetError();
                if (!e) armr_texture_levels_define_v1(texture_levels_.get(),
                    BoundTextureForUploadTarget(target),target,level,width,height);
                else LatchGuestGlError(e);
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glCopyTexSubImage2D",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLenum target = static_cast<GLenum>((*registers)[0]);
                const GLint level = static_cast<GLint>((*registers)[1]);
                const GLint x_offset = static_cast<GLint>((*registers)[2]);
                const GLint y_offset = static_cast<GLint>((*registers)[3]);
                const GLint x = static_cast<GLint>((*registers)[4]);
                const GLint y = static_cast<GLint>((*registers)[5]);
                const GLsizei width = static_cast<GLsizei>((*registers)[6]);
                const GLsizei height = static_cast<GLsizei>((*registers)[7]);
                (*registers)[0] = 0;
                if (!gate("glCopyTexSubImage2D", dispatch_error))
                    return false;
                glCopyTexSubImage2D(target, level, x_offset, y_offset, x, y,
                                    width, height);
                return CheckGlCall("glCopyTexSubImage2D", dispatch_error);
            },
            error))
        return false;
    // Rust validates block geometry, signed AAPCS widths and exact
    // client extent. A bound owned unpack buffer uses only native offsets.
    const ArmrCompressedDriver compressed_driver=[](void* ctx,std::uint32_t op,
            const ArmrCompressedCall* c,const std::uint8_t* bytes,std::uint64_t offset,
            std::uint32_t pbo) noexcept -> std::uint32_t {
        auto* g=static_cast<NativeGles*>(ctx);
        const void* data=pbo?reinterpret_cast<const void*>(static_cast<std::uintptr_t>(offset)):bytes;
        try {
            const auto texture=g->BoundTextureForUploadTarget(c->target);
            if(texture&&!armr_texture_has_v1(g->texture_objects_.get(),texture))return GL_INVALID_OPERATION;
            switch(op) {
                case 0:glCompressedTexImage2D(c->target,c->level,c->format,c->width,c->height,
                    c->border,c->image_size,data);break;
                case 1:glCompressedTexSubImage2D(c->target,c->level,c->x,c->y,c->width,c->height,
                    c->format,c->image_size,data);break;
                case 2:glCompressedTexImage3D(c->target,c->level,c->format,c->width,c->height,c->depth,
                    c->border,c->image_size,data);break;
                case 3:glCompressedTexSubImage3D(c->target,c->level,c->x,c->y,c->z,c->width,c->height,c->depth,
                    c->format,c->image_size,data);break;
                default:return GL_INVALID_ENUM;
            }
            auto e=glGetError();
            // Preserve only the previous narrow 2D missing-level fallback.
            // Do not redefine a real level, or retry a failed PBO operation.
            bool defined=(op==0||op==2)&&e==GL_NO_ERROR;
            if(op==1&&!pbo&&bytes&&e==GL_INVALID_OPERATION&&c->width>0&&c->height>0&&
                    c->x==0&&c->y==0&&g->CanDefineMissingTextureLevel(texture,c->target,c->level)) {
                glCompressedTexImage2D(c->target,c->level,c->format,c->width,c->height,0,c->image_size,data);
                e=glGetError();defined=e==GL_NO_ERROR;
            }
            if(defined)armr_texture_levels_define_v1(g->texture_levels_.get(),texture,c->target,
                c->level,c->width,c->height);
            return e;
        }catch(...){return GL_OUT_OF_MEMORY;}
    };
    const ArmrCompressedRead compressed_read=[](void* ctx,std::uint64_t a,void* d,std::size_t n)
            noexcept -> std::int32_t {
        try{return static_cast<NativeGles*>(ctx)->memory_->Read(a,d,n);}catch(...){return 0;}
    };
    for(std::uint32_t op=0;const char* name=armr_compressed_name_v1(op);++op) {
        if(!registry->Register(name,[this,gate,op,name,compressed_driver,compressed_read](
                Registers* r,std::string* dispatch_error) {
            std::uint64_t args[11]{};
            std::copy_n(r->general.begin(),8,args);
            (*r)[0]=0;
            // 2D sub and 3D image have one stack argument; 3D sub three.
            const std::size_t stack_words=op==0?0:op==3?3:1;
            if(stack_words&&(!r->stack_pointer||
                r->stack_pointer>std::numeric_limits<std::uint64_t>::max()-stack_words*8||
                !memory_->Read(r->stack_pointer,args+8,stack_words*8))) {
                SetError(dispatch_error,std::string(name)+" guest stack arguments are unreadable");
                return false;
            }
            if(!gate(name,dispatch_error))return false;
            if(op>=2&&(!HasGlesCoreMinor('0')||!eglGetProcAddress(name))) {
                LatchInvalidOperationError();return true;
            }
            std::scoped_lock lock(texture_mutex_,mapped_range_mutex_);
            GLint pbo=0;std::uint32_t pending=0;
            if(!PixelState(0x88ef,pbo,true,pending)){LatchGuestGlError(pending);return true;}
            std::uint64_t capacity=0;
            if(pbo) {
                if(!armr_gl_buffer_has_v1(guest_buffers_.get(),static_cast<GLuint>(pbo))) {
                    LatchInvalidOperationError();return true;
                }
                // Guest buffer allocations are bounded to 256 MiB.
                GLint size=0;
                glGetBufferParameteriv(0x88ec /* GL_PIXEL_UNPACK_BUFFER */,GL_BUFFER_SIZE,&size);
                if(const auto e=glGetError()){LatchGuestGlError(e);return true;}
                ArmrMappedBuffer map{};
                if(size<0||armr_mapped_buffers_get_v1(mapped_range_buffers_.get(),static_cast<GLuint>(pbo),&map)) {
                    LatchInvalidOperationError();return true;
                }
                capacity=static_cast<std::uint64_t>(size);
            }
            const auto status=armr_compressed_upload_v1(op,&args,pbo!=0,capacity,this,compressed_driver,compressed_read);
            if(status==ARMR_GLES_BAD_GUEST_MEMORY) {
                SetError(dispatch_error,std::string(name)+" guest compressed bytes are unreadable");
                return false;
            }
            LatchGuestGlError(status);return true;
        },error))return false;
    }
    if (!registry->Register(
            "glGenerateMipmap",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLenum target = static_cast<GLenum>((*registers)[0]);
                (*registers)[0] = 0;
                if (!gate("glGenerateMipmap", dispatch_error)) return false;
                std::lock_guard texture_lock(texture_mutex_);
                glGenerateMipmap(target);
                const auto e = glGetError();
                if (!e) armr_texture_levels_generated_v1(texture_levels_.get(),
                                   BoundTextureForUploadTarget(target),target);
                else LatchGuestGlError(e);
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glReleaseShaderCompiler",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                (*registers)[0] = 0;
                if (!gate("glReleaseShaderCompiler", dispatch_error))
                    return false;
                glReleaseShaderCompiler();
                return CheckGlCall("glReleaseShaderCompiler", dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glShaderBinary",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLsizei count = static_cast<GLsizei>((*registers)[0]);
                const std::uint64_t shaders = (*registers)[1];
                const GLenum format = static_cast<GLenum>((*registers)[2]);
                const std::uint64_t binary = (*registers)[3];
                const GLsizei length = static_cast<GLsizei>((*registers)[4]);
                (*registers)[0] = 0;
                if (count < 0 || length < 0 ||
                    static_cast<std::uint64_t>(length) > kMaxBufferData) {
                    SetError(dispatch_error,
                             "glShaderBinary size exceeds the supported bound");
                    return false;
                }
                std::vector<GLuint> names(static_cast<std::size_t>(count), 0);
                if (count != 0 && shaders != 0 &&
                    !memory_->Read(shaders, names.data(),
                                   names.size() * sizeof(GLuint))) {
                    SetError(dispatch_error,
                             "glShaderBinary shaders are unreadable");
                    return false;
                }
                std::vector<std::uint8_t> host(
                    static_cast<std::size_t>(length));
                if (length != 0 && binary != 0 &&
                    !memory_->Read(binary, host.data(), host.size())) {
                    SetError(dispatch_error,
                             "glShaderBinary binary is unreadable");
                    return false;
                }
                if (!gate("glShaderBinary", dispatch_error)) return false;
                glShaderBinary(count, names.data(), format, host.data(),
                               length);
                return CheckGlCall("glShaderBinary", dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glValidateProgram",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLuint program = static_cast<GLuint>((*registers)[0]);
                (*registers)[0] = 0;
                if (!gate("glValidateProgram", dispatch_error)) return false;
                glValidateProgram(program);
                return CheckGlCall("glValidateProgram", dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glDetachShader",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLuint program = static_cast<GLuint>((*registers)[0]);
                const GLuint shader = static_cast<GLuint>((*registers)[1]);
                (*registers)[0] = 0;
                if (!gate("glDetachShader", dispatch_error)) return false;
                std::lock_guard lock(shader_objects_mutex_);
                if (!OwnsProgram(program) || !OwnsShader(shader)) {
                    const auto known_program=OwnsProgram(program)||OwnsShader(program);
                    const auto known_shader=OwnsShader(shader)||OwnsProgram(shader);
                    LatchGuestGlError(known_program&&known_shader?GL_INVALID_OPERATION:GL_INVALID_VALUE);
                    return true;
                }
                glDetachShader(program, shader);
                if (auto e=glGetError();e!=GL_NO_ERROR) {LatchGuestGlError(e); return true;}
                (void)RetireShaderObjectLocked(ARMR_SHADER_OBJECT,shader);
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "glVertexAttrib1f",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLuint index = static_cast<GLuint>((*registers)[0]);
                const float x = FloatArgument(*registers, 0);
                (*registers)[0] = 0;
                if (!gate("glVertexAttrib1f", dispatch_error)) return false;
                glVertexAttrib1f(index, x);
                return CheckGlCall("glVertexAttrib1f", dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glVertexAttrib1fv",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLuint index = static_cast<GLuint>((*registers)[0]);
                const std::uint64_t value = (*registers)[1];
                (*registers)[0] = 0;
                GLfloat host[1] = {0.0F};
                if (value != 0 &&
                    !memory_->Read(value, host, sizeof(host))) {
                    SetError(dispatch_error,
                             "glVertexAttrib1fv value is unreadable");
                    return false;
                }
                if (!gate("glVertexAttrib1fv", dispatch_error)) return false;
                glVertexAttrib1fv(index, host);
                return CheckGlCall("glVertexAttrib1fv", dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glVertexAttrib2f",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLuint index = static_cast<GLuint>((*registers)[0]);
                const float x = FloatArgument(*registers, 0);
                const float y = FloatArgument(*registers, 1);
                (*registers)[0] = 0;
                if (!gate("glVertexAttrib2f", dispatch_error)) return false;
                glVertexAttrib2f(index, x, y);
                return CheckGlCall("glVertexAttrib2f", dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glVertexAttrib3f",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLuint index = static_cast<GLuint>((*registers)[0]);
                const float x = FloatArgument(*registers, 0);
                const float y = FloatArgument(*registers, 1);
                const float z = FloatArgument(*registers, 2);
                (*registers)[0] = 0;
                if (!gate("glVertexAttrib3f", dispatch_error)) return false;
                glVertexAttrib3f(index, x, y, z);
                return CheckGlCall("glVertexAttrib3f", dispatch_error);
            },
            error))
        return false;
    if (!registry->Register(
            "glVertexAttrib4f",
            [this, gate](Aarch64ImportRegistry::Registers* registers,
                          std::string* dispatch_error) {
                const GLuint index = static_cast<GLuint>((*registers)[0]);
                const float x = FloatArgument(*registers, 0);
                const float y = FloatArgument(*registers, 1);
                const float z = FloatArgument(*registers, 2);
                const float w = FloatArgument(*registers, 3);
                (*registers)[0] = 0;
                if (!gate("glVertexAttrib4f", dispatch_error)) return false;
                glVertexAttrib4f(index, x, y, z, w);
                return CheckGlCall("glVertexAttrib4f", dispatch_error);
            },
            error))
        return false;
    return true;
}

// Guest-visible EGL + ANativeWindow surface lifecycle. Single-threaded games
// (Candy) never call these: the owner thread keeps the one pre-made
// window surface + context bound at init. Unity's GfxDevice instead drives
// the whole EGL lifecycle on a dedicated render thread, so these handlers mint
// a shared host context + a pbuffer surface per calling thread and bind them
// there; Present() then read-backs + GDI-composites that surface to the
// window, so a pbuffer is sufficient (the ANGLE window surface's own present
// does not composite on this path regardless). EGL-level failures return
// EGL_FALSE/EGL_NO_* so the guest can see a real error rather than abort.
bool NativeGles::RegisterGuestSurfaceImports(Aarch64ImportRegistry* registry,
                                             std::string* error) {
    if (registry == nullptr) {
        SetError(error, "native GLES surface import registry is null");
        return false;
    }
    using Registers = Aarch64ImportRegistry::Registers;

    const ArmrEglRead egl_read=[](void* ctx,std::uint64_t addr,void* dst,std::size_t n) noexcept -> std::int32_t {
        try{return static_cast<NativeGles*>(ctx)->memory_->Read(addr,dst,n);}catch(...){return 0;}
    };
    const ArmrEglWrite egl_write=[](void* ctx,std::uint64_t addr,const void* src,std::size_t n) noexcept -> std::int32_t {
        try{auto* m=static_cast<NativeGles*>(ctx)->memory_;return src?m->Write(addr,src,n):m->IsWritableRange(addr,n);}catch(...){return 0;}
    };
    const ArmrEglConfigs enumerate=[](void* ctx,const std::int32_t* attrs,std::uint64_t* out,std::size_t cap,std::size_t* matched) noexcept -> std::uint32_t {
        try {
            auto* g=static_cast<NativeGles*>(ctx);
            // The guest window is a pbuffer copied into our display target. We
            // admit real GLES pbuffer configs in the root's RGB/depth family
            // with different sample counts. Do not invent 4x if none exists.
            const auto query=[&](EGLConfig* result,EGLint size,EGLint* count){
                return attrs?eglChooseConfig(g->display_,attrs,result,size,count):
                             eglGetConfigs(g->display_,result,size,count);
            };
            EGLint n=0;*matched=0;
            if(!query(nullptr,0,&n))return eglGetError();
            if(n<=0)return n==0?EGL_SUCCESS:EGL_BAD_ALLOC;
            if(n>4096)return EGL_BAD_ALLOC;
            std::vector<EGLConfig> all(n);EGLint written=0;
            if(!query(all.data(),n,&written))return eglGetError();
            if(written<0||written>n)return EGL_BAD_ALLOC;
            constexpr EGLint props[]={EGL_RED_SIZE,EGL_GREEN_SIZE,EGL_BLUE_SIZE,EGL_ALPHA_SIZE,EGL_DEPTH_SIZE,EGL_STENCIL_SIZE,EGL_COLOR_BUFFER_TYPE};
            EGLint root[7]{};
            for(int i=0;i<7;++i)if(!eglGetConfigAttrib(g->display_,g->config_,props[i],root+i))return eglGetError();
            for(int j=0;j<written;++j){auto config=all[j];bool compatible=true;
                for(int i=0;i<7;++i){EGLint val=0;if(!eglGetConfigAttrib(g->display_,config,props[i],&val))return eglGetError();if(val!=root[i]){compatible=false;break;}}
                if(!compatible)continue;
                EGLint surface=0,render=0;if(!eglGetConfigAttrib(g->display_,config,EGL_SURFACE_TYPE,&surface)||!eglGetConfigAttrib(g->display_,config,EGL_RENDERABLE_TYPE,&render))return eglGetError();
                if(!(surface&EGL_PBUFFER_BIT)||!(render&(EGL_OPENGL_ES2_BIT|0x40)))continue;
                if(*matched>=cap)return EGL_BAD_ALLOC;
                out[(*matched)++]=reinterpret_cast<std::uint64_t>(config);
            }
            return EGL_SUCCESS;
        }catch(...){return EGL_BAD_ALLOC;}
    };
    const auto finish_egl=[this](Registers* r,std::uint32_t status,std::uint64_t result,std::string* e)->bool {
        if(status==EGL_SUCCESS){(*r)[0]=result;return true;}
        (*r)[0]=0;
        if(status==ARMR_EGL_BAD_MEMORY){SetError(e,"native EGL guest memory is invalid");return false;}
        (void)eglGetError();
        armr_egl_set_error_v1(guest_egl_state_.get(),status);
        return true;
    };
    const auto owns_display=[this](std::uint64_t guest){
        return initialized_&&!shutdown_&&display_!=EGL_NO_DISPLAY&&
            armr_egl_resolve_v2(guest_egl_state_.get(),ARMR_EGL_DISPLAY_OBJECT,guest)==reinterpret_cast<std::uint64_t>(display_);
    };
    const auto display_status=[this,owns_display](std::uint64_t guest)->std::uint32_t {
        if(!owns_display(guest))return EGL_BAD_DISPLAY;
        return armr_egl_active_v3(guest_egl_state_.get())?EGL_SUCCESS:EGL_NOT_INITIALIZED;
    };
    const auto valid_config=[this](std::uint64_t guest){
        return reinterpret_cast<EGLConfig>(armr_egl_resolve_v2(guest_egl_state_.get(),ARMR_EGL_CONFIG_OBJECT,guest));
    };
    const auto native_context=[this](std::uint64_t guest){
        return reinterpret_cast<EGLContext>(armr_egl_resolve_v2(guest_egl_state_.get(),ARMR_EGL_CONTEXT_OBJECT,guest));
    };
    const auto native_surface=[this](std::uint64_t guest){
        return reinterpret_cast<EGLSurface>(armr_egl_resolve_v2(guest_egl_state_.get(),ARMR_EGL_SURFACE_OBJECT,guest));
    };
    // Write an EGLint to a guest out-pointer when it is non-null.
    const auto write_guest_int =
        [this](std::uint64_t address, EGLint value,
               std::string* write_error) -> bool {
        if (address == 0) return true;
        if (!memory_->Write(address, &value, sizeof(value))) {
            SetError(write_error, "native GLES integer output is invalid");
            return false;
        }
        return true;
    };
    // Publish a NUL-terminated string into guest memory (cached per site).
    const auto publish_string =
        [this](const char* text, std::uint64_t* cache,
               std::string* write_error) -> std::uint64_t {
        if (*cache != 0) return *cache;
        const std::size_t length = std::strlen(text) + 1;
        const std::uint64_t address = heap_->Allocate(length);
        if (address == 0 || !memory_->Write(address, text, length)) {
            if (address != 0) (void)heap_->Release(address, nullptr);
            SetError(write_error, "native GLES string publish failed");
            return 0;
        }
        *cache = address;
        return address;
    };
    // Create the render-thread surface (a pbuffer sized to the host window).
    const auto create_render_surface = [this](EGLConfig cfg) -> EGLSurface {
        auto w=surface_width_,h=surface_height_;
#ifndef _WIN32
        if(worker_window_context_!=EGL_NO_CONTEXT) {
            std::lock_guard lock(cpu_window_lock_);
            if(cpu_w_>0 && cpu_h_>0) {w=cpu_w_; h=cpu_h_;}
        }
#endif
        const EGLint attributes[]={EGL_WIDTH,w,EGL_HEIGHT,h,EGL_NONE};
        return eglCreatePbufferSurface(display_, cfg, attributes);
    };
    // The single guest ANativeWindow struct address, lazily allocated. The
    // guest only ever passes it back through eglCreateWindowSurface and the
    // ANativeWindow_* accessors, so the layout only needs to be a stable,
    // non-null token carrying the window geometry.
    const auto ensure_native_window =
        [this](std::string* alloc_error) -> std::uint64_t {
        if (guest_native_window_ != 0) return guest_native_window_;
        const std::uint64_t address = heap_->AllocatePinned(64);
        if (address == 0) {
            SetError(alloc_error, "native GLES ANativeWindow alloc failed");
            return 0;
        }
        std::array<EGLint, 16> fields{};
        fields[0] = 0x41524D52;  // 'ARMR' magic
        fields[1] = static_cast<EGLint>(surface_width_);
        fields[2] = static_cast<EGLint>(surface_height_);
        fields[3] = 1;  // WINDOW_FORMAT_RGBA_8888
        if (!memory_->Write(address, fields.data(),
                            fields.size() * sizeof(EGLint))) {
            (void)heap_->ReleasePinned(address, nullptr);
            SetError(alloc_error, "native GLES ANativeWindow init failed");
            return 0;
        }
        guest_native_window_ = address;
        return address;
    };

    if (!registry->Register("eglGetDisplay",
        [this,finish_egl](Registers* r,std::string* e){
            if((*r)[0]!=0)return finish_egl(r,EGL_BAD_PARAMETER,0,e);
            if(display_==EGL_NO_DISPLAY)return finish_egl(r,EGL_BAD_DISPLAY,0,e);
            return finish_egl(r,EGL_SUCCESS,armr_egl_current_v2(guest_egl_state_.get(),
                ARMR_EGL_DISPLAY_OBJECT,reinterpret_cast<std::uint64_t>(display_)),e);
        },error))return false;
    if (!registry->Register("eglGetCurrentDisplay",
        [this](Registers* r,std::string*) {
            (*r)[0]=armr_egl_active_v3(guest_egl_state_.get())&&eglGetCurrentDisplay()==display_?armr_egl_current_v2(guest_egl_state_.get(),
                ARMR_EGL_DISPLAY_OBJECT,reinterpret_cast<std::uint64_t>(display_)):0;
            return true;
        },error))return false;
    if (!registry->Register("eglInitialize",
        [this,owns_display,finish_egl,egl_read,egl_write](Registers* r,std::string* e){
            std::scoped_lock lock(guest_egl_mutex_);
            if(!owns_display((*r)[0]))return finish_egl(r,EGL_BAD_DISPLAY,0,e);
            if(!armr_egl_add_v2(guest_egl_state_.get(),ARMR_EGL_CONFIG_OBJECT,reinterpret_cast<std::uint64_t>(config_),ARMR_EGL_ROOT))
                return finish_egl(r,EGL_BAD_ALLOC,0,e);
            const auto code=armr_egl_ints_v1((*r)[1],guest_egl_major_,(*r)[2],guest_egl_minor_,0,this,egl_read,egl_write);
            if(code!=EGL_SUCCESS)return finish_egl(r,code,0,e);
            if(!armr_egl_activate_v3(guest_egl_state_.get()))return finish_egl(r,EGL_BAD_ALLOC,0,e);
            return finish_egl(r,EGL_SUCCESS,EGL_TRUE,e);
        },error))return false;
    if (!registry->Register("eglGetError",
        [this](Registers* r,std::string*) {
            const auto native=eglGetError();
            if(native!=EGL_SUCCESS)armr_egl_set_error_v1(guest_egl_state_.get(),native);
            (*r)[0]=armr_egl_take_error_v1(guest_egl_state_.get());
            return true;
        },error))return false;
    for(std::uint32_t op=0;const char* name=armr_egl_sync_name_v1(op);++op) {
        if(!registry->Register(name,[this,op,display_status,finish_egl,egl_read,egl_write](
                Registers* r,std::string* e) {
            std::scoped_lock lock(guest_egl_mutex_);
            if(const auto status=display_status((*r)[0]);status!=EGL_SUCCESS)return finish_egl(r,status,0,e);
            if(!egl_fence_sync_available_||(op==4&&!egl_wait_sync_available_))
                return finish_egl(r,EGL_BAD_ACCESS,0,e);
            std::uint64_t args[4]{};std::copy_n(r->general.begin(),4,args);
            std::uint64_t result=0;
            const auto status=armr_egl_sync_dispatch_v1(guest_egl_state_.get(),op,&args,&result,this,
                IssueEglSyncDriver,egl_read,egl_write);
            return finish_egl(r,status,result,e);
        },error))return false;
    }
    if (!registry->Register("eglQueryString",
        [this,display_status,finish_egl,publish_string](Registers* r,std::string* e){
            if(const auto status=display_status((*r)[0]);status!=EGL_SUCCESS)return finish_egl(r,status,0,e);
            const EGLint name=static_cast<EGLint>((*r)[1]);
            const char* text=nullptr;
            std::uint64_t* cache=nullptr;
            std::string version;
            if(name==EGL_VENDOR){text="ARMR";cache=&guest_egl_vendor_string_;}
            else if(name==EGL_VERSION){version=std::to_string(guest_egl_major_)+"."+std::to_string(guest_egl_minor_)+" ARMR";text=version.c_str();cache=&guest_egl_version_string_;}
            // Only actual complete guest extensions supported by this display.
            else if(name==EGL_EXTENSIONS){
                text=egl_wait_sync_available_?"EGL_KHR_fence_sync EGL_KHR_wait_sync":
                    egl_fence_sync_available_?"EGL_KHR_fence_sync":"";
                cache=&guest_egl_extensions_string_;
            }
            else if(name==EGL_CLIENT_APIS){text="OpenGL_ES";cache=&guest_egl_apis_string_;}
            else return finish_egl(r,EGL_BAD_PARAMETER,0,e);
            std::scoped_lock lock(guest_egl_mutex_);
            const auto address=publish_string(text,cache,e);
            if(!address)return finish_egl(r,EGL_BAD_ALLOC,0,e);
            return finish_egl(r,EGL_SUCCESS,address,e);
        },error))return false;
    if (!registry->Register("eglBindAPI",
        [finish_egl](Registers* r,std::string* e){
            if(static_cast<EGLenum>((*r)[0])!=EGL_OPENGL_ES_API)return finish_egl(r,EGL_BAD_PARAMETER,0,e);
            return finish_egl(r,eglBindAPI(EGL_OPENGL_ES_API)?EGL_SUCCESS:eglGetError(),EGL_TRUE,e);
        },error))return false;
    if (!registry->Register("eglQueryAPI",
        [](Registers* r,std::string*){(*r)[0]=eglQueryAPI();return true;},error))return false;
    for(const bool choose:{false,true}) {
        if(!registry->Register(choose?"eglChooseConfig":"eglGetConfigs",
            [this,choose,display_status,finish_egl,egl_read,egl_write,enumerate](Registers* r,std::string* e){
                if(const auto status=display_status((*r)[0]);status!=EGL_SUCCESS)return finish_egl(r,status,0,e);
                std::uint64_t args[5]{};for(std::size_t i=0;i<5;++i)args[i]=(*r)[i];
                const auto code=armr_egl_choose_v2(guest_egl_state_.get(),choose,args,this,egl_read,egl_write,enumerate);
                return finish_egl(r,code,EGL_TRUE,e);
            },error))return false;
    }
    if (!registry->Register("eglGetConfigAttrib",
        [this,display_status,valid_config,finish_egl,egl_read,egl_write](Registers* r,std::string* e){
            if(const auto status=display_status((*r)[0]);status!=EGL_SUCCESS)return finish_egl(r,status,0,e);
            if(!valid_config((*r)[1]))return finish_egl(r,EGL_BAD_CONFIG,0,e);
            const EGLint attribute=static_cast<EGLint>((*r)[2]);EGLint value=0;
            if(!eglGetConfigAttrib(display_,valid_config((*r)[1]),attribute,&value))return finish_egl(r,eglGetError(),0,e);
            const auto code=armr_egl_ints_v1((*r)[3],armr_egl_config_value_v1(attribute,value),0,0,1,this,egl_read,egl_write);
            return finish_egl(r,code,EGL_TRUE,e);
        },error))return false;
    if (!registry->Register("eglCreateContext",
        [this,display_status,valid_config,native_context,finish_egl,egl_read,egl_write](Registers* r,std::string* e){
            std::scoped_lock lock(guest_egl_mutex_);
            if(const auto status=display_status((*r)[0]);status!=EGL_SUCCESS)return finish_egl(r,status,0,e);
            if(!valid_config((*r)[1]))return finish_egl(r,EGL_BAD_CONFIG,0,e);
            const auto share=(*r)[2]?native_context((*r)[2]):rendering_context_;
            if(share==EGL_NO_CONTEXT)return finish_egl(r,EGL_BAD_CONTEXT,0,e);
            ArmrEglAttributes attrs{};
            const auto code=armr_egl_attributes_v1((*r)[3],ARMR_EGL_CONTEXT,this,egl_read,egl_write,&attrs);
            if(code!=EGL_SUCCESS)return finish_egl(r,code,0,e);
            if(!eglBindAPI(EGL_OPENGL_ES_API))return finish_egl(r,eglGetError(),0,e);
            // Driver resource namespace is one explicit internal share group.
            auto context=eglCreateContext(display_,valid_config((*r)[1]),share,attrs.words);
            if(context==EGL_NO_CONTEXT)return finish_egl(r,eglGetError(),0,e);
            const auto guest=armr_egl_add_v2(guest_egl_state_.get(),ARMR_EGL_CONTEXT_OBJECT,reinterpret_cast<std::uint64_t>(context),0);
            if(!guest){
                // Do not destroy another admitted object if a driver ever
                // unexpectedly repeats a still-live native identity.
                if(!armr_egl_current_v2(guest_egl_state_.get(),ARMR_EGL_CONTEXT_OBJECT,reinterpret_cast<std::uint64_t>(context)))
                    (void)eglDestroyContext(display_,context);
                return finish_egl(r,EGL_BAD_ALLOC,0,e);
            }
            try {
                std::lock_guard vertex_lock(vertex_context_mutex_);
                for(auto it=vertex_contexts_.begin();it!=vertex_contexts_.end();){
                    // An actual thread may exit without an explicit
                    // eglReleaseThread; Rust TLS then reaps its retired
                    // namespace. Drop only the corresponding old metadata.
                    if(it->second->destroy_requested&&!armr_egl_current_v2(guest_egl_state_.get(),
                        ARMR_EGL_CONTEXT_OBJECT,reinterpret_cast<std::uint64_t>(it->first))){
                        ForgetFramebufferContext(it->first);
                        it=vertex_contexts_.erase(it);
                    }else ++it;
                }
                vertex_contexts_[context]=std::make_shared<VertexContext>();
            } catch(...) {
                (void)eglDestroyContext(display_,context);
                (void)armr_egl_retire_v2(guest_egl_state_.get(),ARMR_EGL_CONTEXT_OBJECT,guest);
                return finish_egl(r,EGL_BAD_ALLOC,0,e);
            }
            ForgetFramebufferContext(context);
            return finish_egl(r,EGL_SUCCESS,guest,e);
        },error))return false;
    for(const bool window:{false,true}){
        if(!registry->Register(window?"eglCreateWindowSurface":"eglCreatePbufferSurface",
            [this,window,display_status,valid_config,finish_egl,egl_read,egl_write,create_render_surface](Registers* r,std::string* e){
                std::scoped_lock lock(guest_egl_mutex_);
                if(const auto status=display_status((*r)[0]);status!=EGL_SUCCESS)return finish_egl(r,status,0,e);
                if(!valid_config((*r)[1]))return finish_egl(r,EGL_BAD_CONFIG,0,e);
                if(window&&(!guest_native_window_||(*r)[2]!=guest_native_window_))return finish_egl(r,EGL_BAD_NATIVE_WINDOW,0,e);
                ArmrEglAttributes attrs{};
                const auto kind=window?ARMR_EGL_WINDOW:ARMR_EGL_PBUFFER;
                const auto code=armr_egl_attributes_v1((*r)[window?3:2],kind,this,egl_read,egl_write,&attrs);
                if(code!=EGL_SUCCESS)return finish_egl(r,code,0,e);
                const auto surface=window?create_render_surface(valid_config((*r)[1])):eglCreatePbufferSurface(display_,valid_config((*r)[1]),attrs.words);
                if(surface==EGL_NO_SURFACE)return finish_egl(r,eglGetError(),0,e);
                const auto guest=armr_egl_add_v2(guest_egl_state_.get(),ARMR_EGL_SURFACE_OBJECT,reinterpret_cast<std::uint64_t>(surface),kind);
                if(!guest){
                    if(!armr_egl_current_v2(guest_egl_state_.get(),ARMR_EGL_SURFACE_OBJECT,reinterpret_cast<std::uint64_t>(surface)))
                        (void)eglDestroySurface(display_,surface);
                    return finish_egl(r,EGL_BAD_ALLOC,0,e);
                }
                return finish_egl(r,EGL_SUCCESS,guest,e);
            },error))return false;
    }
    if(!registry->Register("eglMakeCurrent",
        [this,display_status,native_context,native_surface,finish_egl](Registers* r,std::string* e){
            std::scoped_lock lock(guest_egl_mutex_);
            if(const auto status=display_status((*r)[0]);status!=EGL_SUCCESS)return finish_egl(r,status,0,e);
            const auto context_guest=(*r)[3],draw_guest=(*r)[1],read_guest=(*r)[2];
            const auto previous=eglGetCurrentContext();
            if(!context_guest){
                if(draw_guest||read_guest)return finish_egl(r,EGL_BAD_MATCH,0,e);
                if(!eglMakeCurrent(display_,EGL_NO_SURFACE,EGL_NO_SURFACE,EGL_NO_CONTEXT))return finish_egl(r,eglGetError(),0,e);
                g_guest_explicitly_unbound=true;
                armr_egl_bind_v2(guest_egl_state_.get(),0,0);
                ReleaseVertexContext(previous);
                return finish_egl(r,EGL_SUCCESS,EGL_TRUE,e);
            }
            const auto context=native_context(context_guest);
            if(context==EGL_NO_CONTEXT)return finish_egl(r,EGL_BAD_CONTEXT,0,e);
            const auto draw=native_surface(draw_guest),read=native_surface(read_guest);
            if(draw==EGL_NO_SURFACE||read==EGL_NO_SURFACE)return finish_egl(r,EGL_BAD_SURFACE,0,e);
            if(draw!=read)return finish_egl(r,EGL_BAD_MATCH,0,e);
            const auto owner=OwnerThreadId()==owner_thread_id_;
            if(owner&&!guest_owner_egl_&&(context!=rendering_context_||draw!=surface_))return finish_egl(r,EGL_BAD_ACCESS,0,e);
            if(!armr_egl_prepare_binding_v2(guest_egl_state_.get(),context_guest,draw_guest))
                return finish_egl(r,EGL_BAD_ALLOC,0,e);
            if(!eglMakeCurrent(display_,draw,read,context))return finish_egl(r,eglGetError(),0,e);
            g_guest_explicitly_unbound=false;
            armr_egl_bind_v2(guest_egl_state_.get(),context_guest,draw_guest);
            ReleaseVertexContext(previous);
#ifndef _WIN32
            if(worker_window_context_!=EGL_NO_CONTEXT && !owner){
                const auto flags=armr_egl_flags_v2(guest_egl_state_.get(),ARMR_EGL_SURFACE_OBJECT,draw_guest);
                if(!SetWorkerDrawable(draw_guest,(flags&~ARMR_EGL_ROOT)==ARMR_EGL_WINDOW,e))return false;
            }
#endif
            if(!owner||context!=rendering_context_){
                ClearGlErrors();
                EGLint width=0,height=0;
                if(eglQuerySurface(display_,draw,EGL_WIDTH,&width)&&eglQuerySurface(display_,draw,EGL_HEIGHT,&height))
                    glViewport(0,0,width,height);
            }
            return finish_egl(r,EGL_SUCCESS,EGL_TRUE,e);
        },error))return false;
    if(!registry->Register("eglGetCurrentContext",
        [this](Registers* r,std::string*){
            const auto native=eglGetCurrentContext();
            (*r)[0]=armr_egl_active_v3(guest_egl_state_.get())?armr_egl_current_v2(guest_egl_state_.get(),ARMR_EGL_CONTEXT_OBJECT,reinterpret_cast<std::uint64_t>(native)):0;
            return true;
        },error))return false;
    if(!registry->Register("eglGetCurrentSurface",
        [this,finish_egl](Registers* r,std::string* e){
            const auto which=static_cast<EGLint>((*r)[0]);
            if(which!=EGL_READ&&which!=EGL_DRAW)return finish_egl(r,EGL_BAD_PARAMETER,0,e);
            const auto native=eglGetCurrentSurface(which);
            (*r)[0]=armr_egl_active_v3(guest_egl_state_.get())?armr_egl_current_v2(guest_egl_state_.get(),ARMR_EGL_SURFACE_OBJECT,reinterpret_cast<std::uint64_t>(native)):0;
            return true;
        },error))return false;
    if (!registry->Register("eglSwapBuffers",
        [this,display_status,native_surface,finish_egl](Registers* r,std::string* e){
            std::scoped_lock lock(guest_egl_mutex_);
            if(const auto status=display_status((*r)[0]);status!=EGL_SUCCESS)return finish_egl(r,status,0,e);
            const auto guest=(*r)[1];
            const auto surface=native_surface(guest);
            if(surface==EGL_NO_SURFACE)return finish_egl(r,EGL_BAD_SURFACE,0,e);
            if(!is_current()||eglGetCurrentSurface(EGL_DRAW)!=surface)return finish_egl(r,EGL_BAD_SURFACE,0,e);
            if((armr_egl_flags_v2(guest_egl_state_.get(),ARMR_EGL_SURFACE_OBJECT,guest)&~ARMR_EGL_ROOT)==ARMR_EGL_PBUFFER)
                return finish_egl(r,eglSwapBuffers(display_,surface)?EGL_SUCCESS:eglGetError(),EGL_TRUE,e);
            (*r)[0]=EGL_TRUE;
            return Present("eglSwapBuffers",e);
        },error))return false;
    if (!registry->Register("eglSwapInterval",
        [this,display_status,finish_egl](Registers* r,std::string* e){
            if(const auto status=display_status((*r)[0]);status!=EGL_SUCCESS)return finish_egl(r,status,0,e);
            return finish_egl(r,eglSwapInterval(display_,static_cast<EGLint>((*r)[1]))?EGL_SUCCESS:eglGetError(),EGL_TRUE,e);
        },error))return false;
    if (!registry->Register("eglQuerySurface",
        [this,display_status,native_surface,finish_egl,egl_read,egl_write](Registers* r,std::string* e){
            std::scoped_lock lock(guest_egl_mutex_);
            if(const auto status=display_status((*r)[0]);status!=EGL_SUCCESS)return finish_egl(r,status,0,e);
            const auto surface=native_surface((*r)[1]);
            if(surface==EGL_NO_SURFACE)return finish_egl(r,EGL_BAD_SURFACE,0,e);
            EGLint value=0;
            if(!eglQuerySurface(display_,surface,static_cast<EGLint>((*r)[2]),&value))
                return finish_egl(r,eglGetError(),0,e);
            return finish_egl(r,armr_egl_ints_v1((*r)[3],value,0,0,1,this,egl_read,egl_write),EGL_TRUE,e);
        },error))return false;
    if (!registry->Register("eglQueryContext",
        [this,display_status,native_context,finish_egl,egl_read,egl_write](Registers* r,std::string* e){
            std::scoped_lock lock(guest_egl_mutex_);
            if(const auto status=display_status((*r)[0]);status!=EGL_SUCCESS)return finish_egl(r,status,0,e);
            const auto context=native_context((*r)[1]);
            if(context==EGL_NO_CONTEXT)return finish_egl(r,EGL_BAD_CONTEXT,0,e);
            EGLint value=0;
            if(!eglQueryContext(display_,context,static_cast<EGLint>((*r)[2]),&value))
                return finish_egl(r,eglGetError(),0,e);
            return finish_egl(r,armr_egl_ints_v1((*r)[3],value,0,0,1,this,egl_read,egl_write),EGL_TRUE,e);
        },error))return false;
    if (!registry->Register("eglDestroySurface",
        [this,display_status,native_surface,finish_egl](Registers* r,std::string* e){
            std::scoped_lock lock(guest_egl_mutex_);
            if(const auto status=display_status((*r)[0]);status!=EGL_SUCCESS)return finish_egl(r,status,0,e);
            const auto guest=(*r)[1];
            const auto surface=native_surface(guest);
            if(surface==EGL_NO_SURFACE||(armr_egl_flags_v2(guest_egl_state_.get(),ARMR_EGL_SURFACE_OBJECT,guest)&ARMR_EGL_ROOT))
                return finish_egl(r,EGL_BAD_SURFACE,0,e);
            if(!eglDestroySurface(display_,surface))return finish_egl(r,eglGetError(),0,e);
            (void)armr_egl_retire_v2(guest_egl_state_.get(),ARMR_EGL_SURFACE_OBJECT,guest);
            return finish_egl(r,EGL_SUCCESS,EGL_TRUE,e);
        },error))return false;
    if(!registry->Register("eglDestroyContext",
        [this,display_status,native_context,finish_egl](Registers* r,std::string* e){
            std::scoped_lock lock(guest_egl_mutex_);
            if(const auto status=display_status((*r)[0]);status!=EGL_SUCCESS)return finish_egl(r,status,0,e);
            const auto guest=(*r)[1];
            const auto context=native_context(guest);
            if(context==EGL_NO_CONTEXT||(armr_egl_flags_v2(guest_egl_state_.get(),ARMR_EGL_CONTEXT_OBJECT,guest)&ARMR_EGL_ROOT))
                return finish_egl(r,EGL_BAD_CONTEXT,0,e);
            if(!eglDestroyContext(display_,context))return finish_egl(r,eglGetError(),0,e);
            const auto status=armr_egl_retire_v2(guest_egl_state_.get(),ARMR_EGL_CONTEXT_OBJECT,guest);
            {
                std::lock_guard vertex_lock(vertex_context_mutex_);
                const auto found=vertex_contexts_.find(context);
                if(status==2&&found!=vertex_contexts_.end())found->second->destroy_requested=true;
                else {if(found!=vertex_contexts_.end())vertex_contexts_.erase(found);ForgetFramebufferContext(context);}
            }
            return finish_egl(r,EGL_SUCCESS,EGL_TRUE,e);
        },error))return false;
    if (!registry->Register("eglReleaseThread",
        [this,finish_egl](Registers* r,std::string* e){
            std::scoped_lock lock(guest_egl_mutex_);
            const auto previous=eglGetCurrentContext();
            if(!eglReleaseThread())return finish_egl(r,eglGetError(),0,e);
            (void)armr_egl_take_error_v1(guest_egl_state_.get());
            armr_egl_bind_v2(guest_egl_state_.get(),0,0);
            ReleaseVertexContext(previous);
            return finish_egl(r,EGL_SUCCESS,EGL_TRUE,e);
        },error))return false;
    if (!registry->Register("eglTerminate",
        [this,owns_display,finish_egl](Registers* r,std::string* e){
            std::scoped_lock lock(guest_egl_mutex_);
            if(!owns_display((*r)[0]))return finish_egl(r,EGL_BAD_DISPLAY,0,e);
            if(!armr_egl_deactivate_v3(guest_egl_state_.get()))return finish_egl(r,EGL_BAD_ACCESS,0,e);
            return finish_egl(r,EGL_SUCCESS,EGL_TRUE,e);
        },error))return false;
    if (!registry->Register("eglWaitClient",
        [finish_egl](Registers* r,std::string* e){
            return finish_egl(r,eglWaitClient()?EGL_SUCCESS:eglGetError(),EGL_TRUE,e);
        },error))return false;
    if (!registry->Register("eglWaitGL",
        [finish_egl](Registers* r,std::string* e){
            return finish_egl(r,eglWaitGL()?EGL_SUCCESS:eglGetError(),EGL_TRUE,e);
        },error))return false;
    if (!registry->Register("eglWaitNative",
        [finish_egl](Registers* r,std::string* e){
            return finish_egl(r,eglWaitNative(static_cast<EGLint>((*r)[0]))?EGL_SUCCESS:eglGetError(),EGL_TRUE,e);
        },error))return false;
    // ANativeWindow surface handoff (libandroid). ANativeWindow_fromSurface
    // returns the single host-backed guest window token; the accessors report
    // its geometry. The guest only ever routes the token back through
    // eglCreateWindowSurface.
    if (!registry->Register(
            "ANativeWindow_fromSurface",
            [this, ensure_native_window](Registers* registers,
                                         std::string* dispatch_error) {
                const std::uint64_t window =
                    ensure_native_window(dispatch_error);
                if (window == 0) {
                    (*registers)[0] = 0;
                    return false;
                }
                (*registers)[0] = window;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "ANativeWindow_acquire",
            [ensure_native_window](Registers* registers,
                                   std::string* dispatch_error) {
                (void)ensure_native_window(dispatch_error);
                (*registers)[0] = 0;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "ANativeWindow_release",
            [](Registers* registers, std::string* dispatch_error) {
                (void)dispatch_error;
                (*registers)[0] = 0;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "ANativeWindow_getWidth",
            [this](Registers* r, std::string*) {
                std::lock_guard lock(cpu_window_lock_);
                (*r)[0]=((*r)[0]==guest_native_window_&&guest_native_window_)?static_cast<std::uint32_t>(cpu_w_?cpu_w_:surface_width_):static_cast<std::uint32_t>(-22);
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "ANativeWindow_getHeight",
            [this](Registers* r, std::string*) {
                std::lock_guard lock(cpu_window_lock_);
                (*r)[0]=((*r)[0]==guest_native_window_&&guest_native_window_)?static_cast<std::uint32_t>(cpu_h_?cpu_h_:surface_height_):static_cast<std::uint32_t>(-22);
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "ANativeWindow_getFormat",
            [this](Registers* r, std::string*) {
                std::lock_guard lock(cpu_window_lock_);
                (*r)[0]=((*r)[0]==guest_native_window_&&guest_native_window_)?static_cast<std::uint32_t>(cpu_format_):static_cast<std::uint32_t>(-22);
                return true;
            },error))return false;
    if (!registry->Register("ANativeWindow_setBuffersGeometry",[this](Registers* r,std::string*) {
            std::lock_guard lock(cpu_window_lock_);
            const auto window=(*r)[0];const auto w=static_cast<int32_t>((*r)[1]),h=static_cast<int32_t>((*r)[2]),fmt=static_cast<int32_t>((*r)[3]);
            (*r)[0]=static_cast<std::uint32_t>(-22);
            if(!window||window!=guest_native_window_ || cpu_lock_owner_ || w<0 || h<0 || ((w==0)!=(h==0)) || w>4096 || h>4096 ||
                (fmt!=0&&fmt!=1&&fmt!=2&&fmt!=4))return true;
            cpu_w_=w;cpu_h_=h;cpu_format_=fmt?fmt:1; (*r)[0]=0;return true;
        },error))return false;
    if (!registry->Register(
            "ANativeWindow_query",
            [this, write_guest_int](Registers* registers,
                                    std::string* dispatch_error) {
                const EGLint what = static_cast<EGLint>((*registers)[1]);
                const std::uint64_t value_out = (*registers)[2];
                std::lock_guard lock(cpu_window_lock_);
                if((*registers)[0]!=guest_native_window_||!guest_native_window_) {(*registers)[0]=static_cast<uint32_t>(-22);return true;}
                EGLint value = 0;
                if (what == 0) value = cpu_w_?cpu_w_:surface_width_;
                else if (what == 1) value = cpu_h_?cpu_h_:surface_height_;
                else if (what == 2) value = cpu_format_;
                else {(*registers)[0]=static_cast<uint32_t>(-22);return true;}
                if (!write_guest_int(value_out, value, dispatch_error)) {
                    (*registers)[0] = 0;
                    return false;
                }
                (*registers)[0] = 0;
                return true;
            },
            error))
        return false;
    if (!registry->Register("ANativeWindow_lock",[this](Registers* r,std::string*) {
        const auto window=(*r)[0],out=(*r)[1],dirty=(*r)[2]; (*r)[0]=static_cast<std::uint32_t>(-22);
        std::lock_guard lock(cpu_window_lock_);
        if(!window||window!=guest_native_window_||!out || !memory_->IsWritableRange(out,48) ||
           (dirty&&!memory_->IsWritableRange(dirty,16)))return true;
        if(cpu_lock_owner_) {(*r)[0]=static_cast<std::uint32_t>(-16); return true;}
        const int w=cpu_w_?cpu_w_:surface_width_,h=cpu_h_?cpu_h_:surface_height_;
        std::array<std::uint8_t,48> layout{};
        const size_t bytes=armr_cpu_window_layout_v1(w,h,cpu_format_,1,layout.data());
        if(!bytes)return true;
        if(!cpu_bits_||bytes!=cpu_bytes_){
            const auto next=heap_->AllocatePinned(bytes);
            if(!next){(*r)[0]=static_cast<std::uint32_t>(-12);return true;}
            if(cpu_bits_&&!heap_->ReleasePinned(cpu_bits_,nullptr)){heap_->ReleasePinned(next,nullptr);return false;}
            cpu_bits_=next;cpu_bytes_=bytes;
        }
        if(!armr_cpu_window_layout_v1(w,h,cpu_format_,cpu_bits_,layout.data()) ||
           !memory_->Write(out,layout.data(),layout.size()))return true;
        const std::array<int32_t,4> full{0,0,w,h};
        if(dirty&&!memory_->Write(dirty,full.data(),sizeof full))return true;
        cpu_started_=true;cpu_lock_owner_=OwnerThreadId(); (*r)[0]=0;return true;
    },error))return false;
    if (!registry->Register("ANativeWindow_unlockAndPost",[this](Registers* r,std::string* e) {
        const auto window=(*r)[0];(*r)[0]=static_cast<std::uint32_t>(-22); std::lock_guard lock(cpu_window_lock_);
        if(!window||window!=guest_native_window_||!cpu_lock_owner_||cpu_lock_owner_!=OwnerThreadId())return true;
        CpuImage next; next.pixels.swap(cpu_spare_); next.w=cpu_w_?cpu_w_:surface_width_;next.h=cpu_h_?cpu_h_:surface_height_;next.format=cpu_format_;
        try{next.pixels.resize(cpu_bytes_);}catch(const std::bad_alloc&){cpu_lock_owner_=0;(*r)[0]=static_cast<std::uint32_t>(-12);return true;}
        cpu_lock_owner_=0;
        if(!memory_->Read(cpu_bits_,next.pixels.data(),next.pixels.size())){SetError(e,"CPU window backing is no longer readable");return false;}
        if(cpu_pending_.pixels.capacity()>cpu_spare_.capacity())cpu_pending_.pixels.swap(cpu_spare_);
        cpu_pending_=std::move(next);(*r)[0]=0;return true;
    },error))return false;
    // NDK sensor API (libandroid). Some Unity builds query the sensor
    // manager during startup; reporting "no sensors present" is a
    // legal device state, so the manager token is a nonzero sentinel while
    // every enumeration answers empty.
    if (!registry->Register(
            "ASensorManager_getInstance",
            [](Registers* registers, std::string* dispatch_error) {
                (void)dispatch_error;
                (*registers)[0] = 1;  // nonzero opaque manager token
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "ASensorManager_getSensorList",
            [](Registers* registers, std::string* dispatch_error) {
                (void)dispatch_error;
                (*registers)[0] = 0;  // zero sensors enumerated
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "ASensorManager_getDefaultSensor",
            [](Registers* registers, std::string* dispatch_error) {
                (void)dispatch_error;
                (*registers)[0] = 0;  // no sensor of that type
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "ASensorManager_createEventQueue",
            [](Registers* registers, std::string* dispatch_error) {
                (void)dispatch_error;
                (*registers)[0] = 0;  // queue unavailable -> sensor-less path
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "ASensorManager_destroyEventQueue",
            [](Registers* registers, std::string* dispatch_error) {
                (void)dispatch_error;
                (*registers)[0] = 0;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "ASensorEventQueue_enableSensor",
            [](Registers* registers, std::string* dispatch_error) {
                (void)dispatch_error;
                (*registers)[0] = static_cast<std::uint64_t>(
                    static_cast<std::uint32_t>(-1));
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "ASensorEventQueue_disableSensor",
            [](Registers* registers, std::string* dispatch_error) {
                (void)dispatch_error;
                (*registers)[0] = 0;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "ASensorEventQueue_setEventRate",
            [](Registers* registers, std::string* dispatch_error) {
                (void)dispatch_error;
                (*registers)[0] = 0;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "ASensorEventQueue_hasEvents",
            [](Registers* registers, std::string* dispatch_error) {
                (void)dispatch_error;
                (*registers)[0] = 0;  // queue always empty
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "ASensorEventQueue_getEvents",
            [](Registers* registers, std::string* dispatch_error) {
                (void)dispatch_error;
                (*registers)[0] = 0;  // no events read
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "ASensor_getMinDelay",
            [](Registers* registers, std::string* dispatch_error) {
                (void)dispatch_error;
                (*registers)[0] = 0;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "ASensor_getName",
            [](Registers* registers, std::string* dispatch_error) {
                (void)dispatch_error;
                (*registers)[0] = 0;  // null name
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "ASensor_getResolution",
            [](Registers* registers, std::string* dispatch_error) {
                (void)dispatch_error;
                (*registers)[0] = 0;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "ASensor_getType",
            [](Registers* registers, std::string* dispatch_error) {
                (void)dispatch_error;
                (*registers)[0] = 0;
                return true;
            },
            error))
        return false;
    if (!registry->Register(
            "ASensor_getVendor",
            [](Registers* registers, std::string* dispatch_error) {
                (void)dispatch_error;
                (*registers)[0] = 0;  // null vendor
                return true;
            },
            error))
        return false;
    // Supported Android looper/input imports now belong to the Rust runtime.
    return true;
}

bool NativeGles::MakeCurrent(std::string* error) {
    if (shutdown_ || display_ == EGL_NO_DISPLAY ||
        surface_ == EGL_NO_SURFACE ||
        rendering_context_ == EGL_NO_CONTEXT) {
        SetError(error, "native GLES context is unavailable");
        return false;
    }
    if (owner_thread_id_ != OwnerThreadId()) {
        SetError(error, "native GLES context belongs to a different thread");
        return false;
    }
    if (eglMakeCurrent(display_, surface_, surface_, rendering_context_) !=
        EGL_TRUE) {
        SetError(error,
                 "native GLES could not make its ANGLE context current");
        return false;
    }
    // ANGLE re-initializes the viewport on every context bind; on Android
    // the GLThread's surface sizing would set it next, so restore it here
    // or the guest draws clip to a 0x0 viewport.
    ClearGlErrors();
    glViewport(0, 0, static_cast<GLsizei>(surface_width_),
               static_cast<GLsizei>(surface_height_));
    (void)CheckGlCall("viewport restore on make-current", error);
    return true;
}

bool NativeGles::ClearCurrent(std::string* error) {
    if (shutdown_ || display_ == EGL_NO_DISPLAY ||
        rendering_context_ == EGL_NO_CONTEXT) {
        SetError(error, "native GLES context is unavailable");
        return false;
    }
    if (owner_thread_id_ != OwnerThreadId() || !is_current()) {
        SetError(error, "native GLES context is not current on its owner thread");
        return false;
    }
    if (eglMakeCurrent(display_, EGL_NO_SURFACE, EGL_NO_SURFACE,
                       EGL_NO_CONTEXT) != EGL_TRUE) {
        SetError(error, "native GLES could not clear its current context");
        return false;
    }
    return true;
}

#ifdef _WIN32
bool NativeGles::Show(std::string* error) {
    if (!initialized_ || shutdown_ || window_ == nullptr) {
        SetError(error, "native GLES window is unavailable");
        return false;
    }
    if (owner_thread_id_ != OwnerThreadId()) {
        SetError(error, "native GLES window belongs to a different thread");
        return false;
    }
    if (hosted_) {
        // Surface the host shell so the display child can become visible.
        HWND parent = GetParent(window_);
        if (parent != nullptr) ShowWindow(parent, SW_SHOW);
    }
    ShowWindow(window_, SW_SHOW);
    if (!UpdateWindow(window_) || !IsWindowVisible(window_)) {
        SetError(error, "native GLES could not show its Win32 window");
        return false;
    }
    return true;
}

bool NativeGles::RequestClose(std::string* error) {
    if (!initialized_ || shutdown_ || window_ == nullptr ||
        window_state_ == nullptr) {
        SetError(error, "native GLES close request state is invalid");
        return false;
    }
    if (owner_thread_id_ != OwnerThreadId()) {
        SetError(error,
                 "native GLES close request requires its owner thread");
        return false;
    }
    (void)SendMessageW(window_, WM_CLOSE, 0, 0);
    if (!window_state_->close_requested) {
        SetError(error,
                 "native GLES close request was not accepted by its Win32 window");
        return false;
    }
    return true;
}

bool NativeGles::window_close_requested() const {
    return hosted_ && window_state_ != nullptr &&
           window_state_->close_requested;
}

bool NativeGles::PumpOwnerMessages(std::string* error) {
    if (!initialized_ || shutdown_ || window_ == nullptr ||
        window_state_ == nullptr) {
        SetError(error, "native GLES owner message pump state is invalid");
        return false;
    }
    if (owner_thread_id_ != OwnerThreadId()) {
        SetError(error,
                 "native GLES owner message pump requires its owner thread");
        return false;
    }
    MSG message{};
    // Pump every message on the owner thread's queue. In hosted mode the
    // display child, its fixed render-target host, and the ARMR shell chrome
    // (title bar, status strip, control pill, popovers) all live on this one
    // thread; a window-filtered peek would starve the chrome. In standalone
    // mode the only window is window_ itself, so this is equivalent.
    while (PeekMessageW(&message, nullptr, 0, 0, PM_REMOVE)) {
        if (message.message == WM_QUIT) {
            CancelActivePointer(window_, window_state_.get());
            window_state_->close_requested = true;
            continue;
        }
        TranslateMessage(&message);
        DispatchMessageW(&message);
    }
    // WM_QUIT is a thread message and is not reliably returned by the HWND-
    // filtered loop above. Drain it after pending instance messages so a
    // queued pointer-down is followed by the required cancel before close.
    while (PeekMessageW(&message, nullptr, WM_QUIT, WM_QUIT, PM_REMOVE)) {
        CancelActivePointer(window_, window_state_.get());
        window_state_->close_requested = true;
    }
    if (!window_state_->input_error.empty()) {
        SetError(error, window_state_->input_error);
        return false;
    }
    return true;
}
#endif  // _WIN32: POSIX Show, RequestClose, window_close_requested and
        // PumpOwnerMessages are in native_gles_posix.inc

bool NativeGles::PumpEvents(
    bool* close_requested,
    std::vector<NativePointerEvent>* pointer_events,
    std::string* error) {
    if (!initialized_ || shutdown_ || window_ == nullptr ||
        window_state_ == nullptr || close_requested == nullptr ||
        pointer_events == nullptr) {
        SetError(error, "native GLES event pump arguments are invalid");
        return false;
    }
    if (owner_thread_id_ != OwnerThreadId()) {
        SetError(error, "native GLES event pump requires its owner thread");
        return false;
    }
    *close_requested = false;
    pointer_events->clear();
    if (!PumpOwnerMessages(error)) return false;
    *close_requested = window_state_->close_requested;
    *pointer_events = window_state_->pointer_events;
    return true;
}

bool NativeGles::AcknowledgePointerEvent(
    const NativePointerEvent& event, std::string* error) {
    if (!initialized_ || shutdown_ || window_ == nullptr ||
        window_state_ == nullptr) {
        SetError(error,
                 "native GLES pointer acknowledgement state is invalid");
        return false;
    }
    if (owner_thread_id_ != OwnerThreadId()) {
        SetError(error,
                 "native GLES pointer acknowledgement requires its owner "
                 "thread");
        return false;
    }
    if (window_state_->pointer_events.empty()) {
        SetError(error,
                 "native GLES pointer acknowledgement queue is empty");
        return false;
    }
    const NativePointerEvent& pending =
        window_state_->pointer_events.front();
    if (pending.action != event.action || pending.x != event.x ||
        pending.y != event.y ||
        pending.client_width != event.client_width ||
        pending.client_height != event.client_height ||
        pending.touch_contact != event.touch_contact || pending.device != event.device || pending.finger != event.finger ||
        pending.enqueued_ns != event.enqueued_ns) {
        SetError(error,
                 "native GLES pointer acknowledgement is out of order");
        return false;
    }
    window_state_->pointer_events.erase(
        window_state_->pointer_events.begin());
    return true;
}

bool NativeGles::DrainKeyEvents(std::vector<NativeKeyEvent>* key_events,
                                std::string* error) {
    if (!initialized_ || shutdown_ || window_ == nullptr ||
        window_state_ == nullptr || key_events == nullptr) {
        SetError(error, "native GLES key drain state is invalid");
        return false;
    }
    if (owner_thread_id_ != OwnerThreadId()) {
        SetError(error,
                 "native GLES key drain requires its owner thread");
        return false;
    }
    *key_events = window_state_->key_events;
    window_state_->key_events.clear();
    return true;
}

int NativeGles::ControllerFocusMode() const{
    if(!initialized_||shutdown_||!window_||!window_state_||owner_thread_id_!=OwnerThreadId()||!AcceptWindowInput(window_state_.get()))return 0;
#ifdef _WIN32
    const auto front=GetForegroundWindow();
    return front && GetAncestor(reinterpret_cast<HWND>(window_),GA_ROOT)==front ? 1 : 0;
#else
    if(static_cast<const host_window::NativeWindow*>(native_window_)->offscreen)return 2;
    return SDL_GetKeyboardFocus()==SdlWindow(window_)?1:0;
#endif
}
std::uint64_t NativeGles::NextControllerSampleTime(){return window_state_?NextWindowEventTime(window_state_.get()):0;}
bool NativeGles::EnableWindowStateEvents(std::string* error) {
    if (!initialized_ || shutdown_ || !window_ || !window_state_ ||
        owner_thread_id_ != OwnerThreadId()) {
        SetError(error, "native GLES window state opt-in requires its owner");
        return false;
    }
    window_state_->state_events_enabled = true;
    return true;
}
bool NativeGles::DrainWindowStateEvents(std::vector<NativeWindowStateEvent>* events,
                                         std::string* error) {
    if (!initialized_ || shutdown_ || !window_ || !window_state_ || !events ||
        owner_thread_id_ != OwnerThreadId() || !window_state_->state_events_enabled) {
        SetError(error, "native GLES window state drain requires opted-in owner");
        return false;
    }
    events->clear();
    events->swap(window_state_->state_events);
    return true;
}

std::size_t NativeGles::pending_pointer_event_count() const {
    return window_state_ != nullptr ? window_state_->pointer_events.size()
                                    : 0;
}

// The CPU producer never touches EGL. A private context prevents its upload
// from disturbing guest GL state, buffers, errors or texture bindings.
bool NativeGles::DrainCpuWindow(bool* active,std::string* error) {
    if(!active||OwnerThreadId()!=owner_thread_id_)return false;
    CpuImage next;
    {std::lock_guard lock(cpu_window_lock_);*active=cpu_started_;next=std::move(cpu_pending_);}
    if(next.pixels.empty())return true;
    if(cpu_context_==EGL_NO_CONTEXT){
        const EGLint attr[]={EGL_CONTEXT_CLIENT_VERSION,2,EGL_NONE};
        cpu_context_=eglCreateContext(display_,config_,EGL_NO_CONTEXT,attr);
        if(cpu_context_==EGL_NO_CONTEXT){SetError(error,"CPU presentation context unavailable");return false;}
    }
    const auto prev=eglGetCurrentContext();
    const auto draw=eglGetCurrentSurface(EGL_DRAW),read=eglGetCurrentSurface(EGL_READ);
    if(!eglMakeCurrent(display_,surface_,surface_,cpu_context_)){SetError(error,"CPU surface unavailable");return false;}
    const bool ok=ShowCpuImage(next,error);
    {std::lock_guard lock(cpu_window_lock_);
     if(next.pixels.capacity()>cpu_spare_.capacity())cpu_spare_.swap(next.pixels);}

    if(!eglMakeCurrent(display_,draw,read,prev)){SetError(error,"CPU presentation failed to restore EGL owner");return false;}
    return ok;
}
bool NativeGles::ShowCpuImage(const CpuImage& image,std::string* error){
    if(!cpu_program_) {
        const char* vertex="attribute vec2 p;varying vec2 uv;void main(){gl_Position=vec4(p,0.,1.);uv=vec2(0.5+p.x*0.5,0.5-p.y*0.5);}";
        const char* frag="precision mediump float;uniform sampler2D tex;uniform float opaque;varying vec2 uv;void main(){vec4 c=texture2D(tex,uv);gl_FragColor=vec4(c.rgb,mix(c.a,1.,opaque));}";
        const auto compile=[](GLenum type,const char* text){
            GLuint obj=glCreateShader(type);glShaderSource(obj,1,&text,nullptr);glCompileShader(obj);GLint ok=0;
            glGetShaderiv(obj,GL_COMPILE_STATUS,&ok);if(!ok){glDeleteShader(obj);return GLuint{};}return obj;};
        const auto v=compile(GL_VERTEX_SHADER,vertex),f=compile(GL_FRAGMENT_SHADER,frag);
        if(!v||!f){SetError(error,"CPU presentation shaders unavailable");return false;}
        cpu_program_=glCreateProgram();glAttachShader(cpu_program_,v);glAttachShader(cpu_program_,f);
        glBindAttribLocation(cpu_program_,0,"p");glLinkProgram(cpu_program_);glDeleteShader(v);glDeleteShader(f);GLint ok=0;
        glGetProgramiv(cpu_program_,GL_LINK_STATUS,&ok);if(!ok){SetError(error,"CPU presentation link failed");return false;}
        glUseProgram(cpu_program_);glUniform1i(glGetUniformLocation(cpu_program_,"tex"),0);
        const GLfloat coords[]={-1,-1,1,-1,-1,1,1,1};
        glGenBuffers(1,&cpu_vertices_);glBindBuffer(GL_ARRAY_BUFFER,cpu_vertices_);glBufferData(GL_ARRAY_BUFFER,sizeof coords,coords,GL_STATIC_DRAW);
        glEnableVertexAttribArray(0);glVertexAttribPointer(0,2,GL_FLOAT,GL_FALSE,0,nullptr);
        glGenTextures(1,&cpu_texture_);glBindTexture(GL_TEXTURE_2D,cpu_texture_);
        glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_NEAREST);glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MAG_FILTER,GL_NEAREST);
        glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_WRAP_S,GL_CLAMP_TO_EDGE);glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_WRAP_T,GL_CLAMP_TO_EDGE);
    }
    glViewport(0,0,surface_width_,surface_height_);
    glUniform1f(glGetUniformLocation(cpu_program_,"opaque"),image.format==2?1.f:0.f);
    // An odd-width RGB565 row is not four-byte aligned. This private context
    // owns its pixel-store state; never require app rows to contain padding.
    glPixelStorei(GL_UNPACK_ALIGNMENT,1);
    const GLenum fmt=image.format==4?GL_RGB:GL_RGBA;
    const GLenum type=image.format==4?GL_UNSIGNED_SHORT_5_6_5:GL_UNSIGNED_BYTE;
    if(image.w!=cpu_texture_w_||image.h!=cpu_texture_h_||image.format!=cpu_texture_format_) {
        glTexImage2D(GL_TEXTURE_2D,0,fmt,image.w,image.h,0,fmt,type,image.pixels.data());
        cpu_texture_w_=image.w;cpu_texture_h_=image.h;cpu_texture_format_=image.format;
    }else{
        glTexSubImage2D(GL_TEXTURE_2D,0,0,0,image.w,image.h,fmt,type,image.pixels.data());
    }
    glDrawArrays(GL_TRIANGLE_STRIP,0,4);
    if(!CheckGlCall("CPU window upload/draw",error)||!Present("cpu-native-window",error))return false;
    ++cpu_swaps_;if(cpu_swaps_<=3||cpu_swaps_%20==0){
        const auto n=static_cast<std::size_t>(image.h/2)*image.w+image.w/2;
        const auto* pixel=image.pixels.data()+n*(image.format==4?2u:4u);
        unsigned red,green,blue;
        if(image.format==4){const unsigned bits=pixel[0]|(unsigned(pixel[1])<<8);red=(bits>>11)*255/31;green=((bits>>5)&63)*255/63;blue=(bits&31)*255/31;}
        else{red=pixel[0];green=pixel[1];blue=pixel[2];}
        std::printf("ARMR_CPU_WINDOW swap=%zu size=%dx%d format=%d source_center=%u,%u,%u\n",cpu_swaps_,image.w,image.h,image.format,red,green,blue);}
    return true;
}

#include "native_gles_multisample.inc"
#ifndef _WIN32
#include "native_gles_window_target_posix.inc"
#include "native_gles_worker_window_posix.inc"
#endif

bool NativeGles::Present(std::string_view source, std::string* error) {
    constexpr std::size_t kChannels = 4;
    constexpr std::size_t kMaximumReadback = 64U * 1024U * 1024U;
    if (!initialized_ || shutdown_ || !is_current() || source.empty() ||
        source.size() > 64 || source.find_first_of("\r\n") !=
                                std::string_view::npos) {
        SetError(error, "native GLES present arguments are invalid");
        return false;
    }
    std::size_t sampled = 0;
    std::size_t lit = 0;
    std::size_t nonzero_alpha = 0;
    std::uint32_t maximum_rgb = 0;
    const std::size_t next_present = present_count_ + 1;
    std::size_t capture_present = 0;
    bool capture_requested = false;
    if (!RequestedPresentCapture(&capture_present, &capture_requested,
                                 error))
        return false;
    const std::size_t capture_every = RequestedPresentCaptureEvery();
    const bool capture_this_present =
        (capture_requested && capture_present == next_present) ||
        (capture_every != 0 && (next_present % capture_every) == 0);
    // Snapshot the diagnostics preference once for this process. Keep
    // probing while a slow-starting app is black so the genuine first-lit
    // notification is never lost. Once lit, a direct presentation needs no
    // recurring GPU -> CPU transfer just to maintain a diagnostic counter.
    static const bool diagnostics_requested = host::Env("ARMR_FRAME_DIAGNOSTICS") == "1";
    const bool periodic_probe = (next_present % 120) == 0 &&
        (!lit_pixel_observed_.load(std::memory_order_relaxed) ||
         periodic_pixel_diagnostics_.load(std::memory_order_relaxed) || diagnostics_requested);
    const bool sample_present = next_present <= 3 || periodic_probe || capture_this_present;
    // A direct swap needs no guest GL binding query unless this particular
    // frame is observed. GDI always needs the original binding decision.
    const bool query_binding = sample_present || gdi_present_;
    const auto draw_fbo = query_binding ? bound_framebuffer() : 0U;
    const bool read_present_fb0 =
        (sample_present || gdi_present_) && draw_fbo == 0;
    EGLint guest_width=surface_width_,guest_height=surface_height_;
#ifndef _WIN32
    const bool worker=worker_window_context_!=EGL_NO_CONTEXT && OwnerThreadId()!=owner_thread_id_ &&
        source=="eglSwapBuffers";
    const EGLSurface worker_surface=worker?eglGetCurrentSurface(EGL_DRAW):EGL_NO_SURFACE;
    if(worker && (!eglQuerySurface(display_,worker_surface,EGL_WIDTH,&guest_width) ||
        !eglQuerySurface(display_,worker_surface,EGL_HEIGHT,&guest_height))){
        SetError(error,"worker drawable extent unavailable");return false;
    }
#endif
    const std::size_t width=static_cast<std::size_t>(guest_width),height=static_cast<std::size_t>(guest_height);
    if (read_present_fb0 && (guest_width<=0 || guest_height<=0 || width>kMaximumReadback/kChannels ||
          height>kMaximumReadback/(width*kChannels))) {SetError(error,"native GLES present surface is out of range");return false;}
    // GDI present path: read the backbuffer in BGRA when the driver offers
    // it (ANGLE's D3D11 backbuffer is natively BGRA) so the blit needs no
    // per-pixel swizzle. Falls back to RGBA + an in-place host swizzle.
    std::vector<std::uint8_t>* sampled_pixels = nullptr;
    const bool measure_gdi = gdi_present_ && draw_fbo == 0;
    const auto gdi_started = measure_gdi ? std::chrono::steady_clock::now()
                                         : std::chrono::steady_clock::time_point{};
    // Do not let a guest pixel-pack buffer or a non-default row layout
    // redirect/reshape this host-owned, tightly-packed readback.
    gles_detail::ReadFramebufferScope host_read;
    gles_detail::TightReadback host_pack;
    ResolvedHostRead resolved_read;
    if (read_present_fb0) {
        HarvestGuestGlErrors();
        std::uint32_t before_read=0;
        const bool prepared=host_read.Begin(WindowDefault(),before_read) && host_pack.Begin(before_read) && resolved_read.begin(guest_width,guest_height,WindowDefault());
        LatchGuestGlError(before_read);
        if (!prepared) {
            SetError(error, "native GLES could not prepare host readback layout");
            return false;
        }
    }
    if (gdi_present_ && draw_fbo == 0) {
        try {
            present_bgra_.resize(width * height * kChannels);
        } catch (const std::bad_alloc&) {
            SetError(error, "native GLES present readback allocation failed");
            return false;
        }
        bool got_bgra = false;
        if (bgra_read_supported_) {
            ClearGlErrors();
            glReadPixels(0, 0, static_cast<GLsizei>(guest_width),
                         static_cast<GLsizei>(guest_height), GL_BGRA_EXT,
                         GL_UNSIGNED_BYTE, present_bgra_.data());
            got_bgra = glGetError() == GL_NO_ERROR;
            if (!got_bgra) {
                bgra_read_supported_ = false;
                ClearGlErrors();
            }
        }
        if (!got_bgra) {
            glReadPixels(0, 0, static_cast<GLsizei>(guest_width),
                         static_cast<GLsizei>(guest_height), GL_RGBA,
                         GL_UNSIGNED_BYTE, present_bgra_.data());
            if (!CheckGlCall("glReadPixels(present probe)", error))
                return false;
            // StretchDIBits with BI_RGB and SRCCOPY ignores the high
            // byte. Keep the framebuffer alpha for the diagnostic below.
            if (!armr_present_swap_rb_v1(present_bgra_.data(),
                                         present_bgra_.size())) {
                SetError(error, "native GLES present channel layout is invalid");
                return false;
            }
        }
        ++present_transfer_count_;
        if (sample_present) sampled_pixels = &present_bgra_;
        // In hosted mode the display child shares the shell with the floating
        // toolbar and popovers. device_context_ was acquired once at init, so
        // its WS_CLIPSIBLINGS clip is a stale snapshot that predates those
        // siblings; re-acquire the DC each present so the clip excludes the
        // currently-visible floating chrome and the blit cannot overpaint it.
#ifdef _WIN32
        HDC blit_dc =
            hosted_
                ? GetDCEx(window_, nullptr, DCX_CLIPSIBLINGS)
                : device_context_;
        if (blit_dc != nullptr) {
            BlitPixelsToWindow(blit_dc, present_bgra_.data(),
                               static_cast<std::int32_t>(width),
                               static_cast<std::int32_t>(height));
            if (hosted_) ReleaseDC(window_, blit_dc);
        }
#endif
    }
    const auto gdi_elapsed = measure_gdi
        ? std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now() - gdi_started)
        : std::chrono::nanoseconds::zero();
    // A sampled GDI frame is already in host memory (BGRA). Direct
    // presentation performs a readback only on a diagnostic/capture frame.
    if (sample_present && sampled_pixels == nullptr && draw_fbo == 0) {
        try {
            present_pixels_.resize(width * height * kChannels);
        } catch (const std::bad_alloc&) {
            SetError(error, "native GLES present readback allocation failed");
            return false;
        }
        ClearGlErrors();
        glReadPixels(0, 0, static_cast<GLsizei>(guest_width),
                     static_cast<GLsizei>(guest_height), GL_RGBA,
                     GL_UNSIGNED_BYTE, present_pixels_.data());
        if (!CheckGlCall("glReadPixels(present probe)", error)) return false;
        ++present_transfer_count_;
        sampled_pixels = &present_pixels_;
    }
    if (!resolved_read.restore() || !host_pack.Restore() || !host_read.Restore()) {
        SetError(error, "native GLES could not restore guest readback layout");
        return false;
    }
    if (sampled_pixels != nullptr) {
        ArmrPresentStatsV1 stats{};
        if (!armr_present_stats_v1(sampled_pixels->data(),
                                   sampled_pixels->size(), &stats)) {
            SetError(error, "native GLES sampled frame layout is invalid");
            return false;
        }
        ++present_readback_count_;
        sampled = width * height;
        lit = stats.lit;
        nonzero_alpha = stats.nonzero_alpha;
        maximum_rgb = stats.max_rgb;
        std::printf("ISOMR_PRESENT_WHITE near_white=%u of=%zu\n",
                    static_cast<unsigned>(stats.near_white), sampled);
        if (capture_this_present) {
            // The blit is finished, and the next GDI present overwrites
            // the entire buffer. Convert in place only for the RGBA writer.
            if (gdi_present_ && !armr_present_swap_rb_v1(sampled_pixels->data(),
                                                        sampled_pixels->size())) {
                SetError(error, "native GLES capture channel layout is invalid");
                return false;
            }
            if (!CaptureRequestedFrame(L"ISOMR_PRESENT_CAPTURE_BMP",
                                       "guest-present", *sampled_pixels, width,
                                       height, error))
                return false;
        }
    }
    const std::size_t draw_delta = draw_call_count_ - last_present_draw_count_;
    // Swap the surface bound on the calling thread: the owner thread presents
    // surface_ directly; a guest render thread presents its own surface.
#ifndef _WIN32
    if(worker && !PublishWorkerWindow(worker_surface,guest_width,guest_height,error))return false;
#endif
    const EGLSurface swap_surface = eglGetCurrentSurface(EGL_DRAW);
    if (swap_surface != EGL_NO_SURFACE &&
        eglSwapBuffers(display_, swap_surface) != EGL_TRUE) {
        SetError(error, "native GLES eglSwapBuffers failed with EGL error " +
                            std::to_string(eglGetError()));
        return false;
    }
    // Timestamp successful Present calls only, after the actual swap when the
    // context has a surface. This is host loop pacing, not GPU or scanout time.
    // Order timestamps under the lock in case a guest render thread presents.
    ArmrFrameTimings timing{};
    std::size_t samples = 0, completed = 0, binding_queries = 0;
    double gdi_ms = 0.0;
    {
        std::lock_guard lock(present_timing_mutex_);
        const auto now = std::chrono::steady_clock::now();
        if (!saw_startup_surface_swap_ && swap_surface != EGL_NO_SURFACE) {
            saw_startup_surface_swap_ = true;
            armr_startup_mark_v1(ARMR_STARTUP_FIRST_SURFACE_SWAP);
        }
        if (have_present_cost_tick_) {
            present_intervals_ns_[present_interval_count_++] =
                static_cast<std::uint64_t>(std::chrono::duration_cast<std::chrono::nanoseconds>(
                    now - last_present_cost_tick_).count());
        }
        have_present_cost_tick_ = true;
        last_present_cost_tick_ = now;
        if (query_binding) ++timing_framebuffer_queries_;
        present_cost_gdi_ += gdi_elapsed;
        if (++present_cost_frames_ == present_intervals_ns_.size()) {
            samples = present_interval_count_;
            if (armr_frame_timings(present_intervals_ns_.data(), samples, &timing)) {
                completed = present_cost_frames_;
                binding_queries = timing_framebuffer_queries_;
                gdi_ms = std::chrono::duration<double, std::milli>(present_cost_gdi_).count() /
                         static_cast<double>(completed);
            }
            present_interval_count_ = 0;
            present_cost_frames_ = 0;
            timing_framebuffer_queries_ = 0;
            present_cost_gdi_ = std::chrono::nanoseconds::zero();
        }
    }
    if (completed) {
        const auto ms = [](std::uint64_t ns) { return static_cast<double>(ns) / 1'000'000.0; };
        std::printf("ISOMR_PRESENT_COST frames=%zu gdi=%d gdi_ms_per_frame=%.2f "
                    "frame_interval_ms=%.2f frame_samples=%zu p50_ms=%.3f "
                    "p95_ms=%.3f p99_ms=%.3f max_ms=%.3f fb_binding_queries=%zu "
                    "present_transfers_total=%zu\n",
                    completed, gdi_present_ ? 1 : 0, gdi_ms, ms(timing.mean_ns),
                    samples, ms(timing.p50_ns), ms(timing.p95_ns),
                    ms(timing.p99_ns), ms(timing.max_ns), binding_queries, present_transfer_count_);
        std::fflush(stdout);
    }
    ++present_count_;
    PaceAfterSwap();
    if (sampled != 0) {
        last_sampled_pixel_count_ = sampled;
        last_lit_pixel_count_ = lit;
        last_nonzero_alpha_pixel_count_ = nonzero_alpha;
        last_max_rgb_ = maximum_rgb;
        if (lit != 0) {
            lit_pixel_observed_ = true;
            ++lit_present_count_;
            // Tell the host shell the first genuine frame is up so it can
            // drop the startup panel and show "Running". Post-only, no
            // synchronous coupling.
#ifdef _WIN32
            if (hosted_ && lit_present_count_ == 1 &&
                window_state_ != nullptr &&
                window_state_->host_notify != nullptr) {
                PostMessageW(window_state_->host_notify, kArmrMsgFirstFrame,
                             0, 0);
            }
#endif
        }
    }
    last_present_draw_count_ = draw_call_count_;
    if (sample_present) {
        std::printf(
            "ISOMR_PRESENT_PROBE source=%.*s present=%zu draws=%zu "
            "draw-delta=%zu framebuffer=%u sampled=%zu lit=%zu alpha=%zu "
            "max-rgb=%u\n",
            static_cast<int>(source.size()), source.data(), present_count_,
            draw_call_count_, draw_delta, draw_fbo, sampled, lit,
            nonzero_alpha, maximum_rgb);
    }
    return true;
}

bool NativeGles::is_current() const {
    if (!initialized_ || shutdown_ || eglGetCurrentDisplay() != display_)
        return false;
    const std::uint32_t tid = OwnerThreadId();
    const EGLContext context = eglGetCurrentContext();
    const EGLSurface draw = eglGetCurrentSurface(EGL_DRAW);
    const EGLSurface read = eglGetCurrentSurface(EGL_READ);
    if (tid == owner_thread_id_) {
        if((context==rendering_context_ || (cpu_context_!=EGL_NO_CONTEXT&&context==cpu_context_))&&draw==surface_&&read==surface_)return true;
        if(!guest_owner_egl_)return false;
    }
    // A guest render thread (Unity GfxDevice) bound its own shared context and
    // surface via eglMakeCurrent; accept that pair as current too.
    if (context == EGL_NO_CONTEXT || draw == EGL_NO_SURFACE || draw != read)
        return false;
    return armr_egl_bound_v2(guest_egl_state_.get(),reinterpret_cast<std::uint64_t>(context),
                            reinterpret_cast<std::uint64_t>(draw))!=0;
}

#ifdef _WIN32
bool NativeGles::window_visible() const {
    return initialized_ && !shutdown_ && window_ != nullptr &&
           IsWindowVisible(window_) != FALSE;
}
#endif

bool NativeGles::GetString(std::uint32_t name, std::uint64_t* result,
                           std::string* error) {
    constexpr std::uint32_t kGlVendor = 0x1f00;
    constexpr std::uint32_t kGlRenderer = 0x1f01;
    constexpr std::uint32_t kGlVersion = 0x1f02;
    constexpr std::uint32_t kGlExtensions = 0x1f03;
    constexpr std::uint32_t kGlShadingLanguageVersion = 0x8b8c;
    constexpr std::size_t kMaximumHostString = 64 * 1024;
    if (result == nullptr) {
        SetError(error, "native GLES string result is null");
        return false;
    }
    *result = 0;
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glGetString requires the owned current native GPU context");
        return false;
    }
    std::size_t string_index = 0;
    GLenum host_name = GL_VENDOR;
    if (name == kGlRenderer) {
        string_index = 1;
        host_name = GL_RENDERER;
    } else if (name == kGlVersion) {
        string_index = 2;
        host_name = GL_VERSION;
    } else if (name == kGlShadingLanguageVersion) {
        string_index = 3;
        host_name = static_cast<GLenum>(kGlShadingLanguageVersion);
    } else if (name == kGlExtensions) {
        string_index = 4;
        host_name = GL_EXTENSIONS;
    } else if (name != kGlVendor) {
        (void)glGetString(static_cast<GLenum>(name));
        return true;
    }
    if (string_guest_addresses_[string_index] != 0) {
        *result = string_guest_addresses_[string_index];
        return true;
    }

    const GLubyte* host_string = glGetString(host_name);
    if (host_string == nullptr) {
        SetError(error, "host glGetString returned null for enum " +
                            std::to_string(name));
        return false;
    }
    const char* text = reinterpret_cast<const char*>(host_string);
    std::size_t length = 0;
    while (length < kMaximumHostString && text[length] != '\0') ++length;
    if (length == 0 || length == kMaximumHostString) {
        SetError(error,
                 "host glGetString returned an invalid string for enum " +
                     std::to_string(name));
        return false;
    }
    const std::uint64_t address = heap_->Allocate(length + 1);
    if (address == 0 || !heap_->Write(address, text, length + 1)) {
        if (address != 0) {
            std::string ignored;
            (void)heap_->Release(address, &ignored);
        }
        SetError(error,
                 "native GLES could not copy host string into guest memory");
        return false;
    }
    string_guest_addresses_[string_index] = address;
    *result = address;
    return true;
}

bool NativeGles::GetStringIndexed(std::uint32_t name, std::uint32_t index,
                                  std::uint64_t* result, std::string* error) {
    constexpr std::uint32_t kGlExtensions = 0x1f03;
    if (result == nullptr) {
        SetError(error, "native GLES glGetStringi result is null");
        return false;
    }
    *result = 0;
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glGetStringi requires the owned current native GPU context");
        return false;
    }
    if (name != kGlExtensions) {
        // Only GL_EXTENSIONS is a valid ES3 glGetStringi target; surface the
        // real host error for any other pname so the caller sees it.
        (void)glGetStringi(static_cast<GLenum>(name), index);
        return true;
    }
    const auto cached = indexed_string_guest_addresses_.find(index);
    if (cached != indexed_string_guest_addresses_.end()) {
        *result = cached->second;
        return true;
    }
    const GLubyte* host_extensions = glGetString(GL_EXTENSIONS);
    if (host_extensions == nullptr) {
        SetError(error,
                 "host glGetString returned null for GL_EXTENSIONS");
        return false;
    }
    const std::string_view all =
        reinterpret_cast<const char*>(host_extensions);
    // GL_EXTENSIONS is a single space-delimited token list; select the index-th
    // token. An out-of-range index is an error the caller detects via NULL.
    std::size_t cursor = 0;
    std::string_view selected;
    for (std::uint32_t i = 0; i <= index; ++i) {
        while (cursor < all.size() && all[cursor] == ' ') ++cursor;
        if (cursor >= all.size()) break;
        const std::size_t end = all.find(' ', cursor);
        const std::size_t stop =
            end == std::string_view::npos ? all.size() : end;
        if (i == index) selected = all.substr(cursor, stop - cursor);
        cursor = stop;
    }
    if (selected.empty()) {
        // Out-of-range index: return NULL and leave the host GL error pending.
        (void)glGetStringi(static_cast<GLenum>(name), index);
        return true;
    }
    const std::uint64_t address = heap_->Allocate(selected.size() + 1);
    if (address == 0 ||
        !heap_->Write(address, selected.data(), selected.size()) ||
        !heap_->Write(address + selected.size(), "\0", 1)) {
        if (address != 0) {
            std::string ignored;
            (void)heap_->Release(address, &ignored);
        }
        SetError(error,
                 "native GLES could not copy indexed string into guest memory");
        return false;
    }
    indexed_string_guest_addresses_.emplace(index, address);
    *result = address;
    return true;
}

std::size_t NativeGles::texture_count() const {
    std::lock_guard lock(texture_mutex_);
    return armr_texture_count_v1(texture_objects_.get());
}

bool NativeGles::DeleteCurrentTextures(std::string* error) {
    std::lock_guard lock(texture_mutex_);
    std::vector<GLuint> names(armr_texture_count_v1(texture_objects_.get()));
    if (names.empty()) return true;
    if (armr_texture_copy_v1(texture_objects_.get(),names.data(),names.size())!=names.size()) {
        SetError(error,"native GLES texture ownership snapshot changed");
        return false;
    }
    ClearGlErrors();
    glDeleteTextures(static_cast<GLsizei>(names.size()),names.data());
    if (!CheckGlCall("glDeleteTextures shutdown",error)) return false;
    for (const auto name:names) armr_texture_levels_forget_v1(texture_levels_.get(),name);
    armr_texture_forget_v1(texture_objects_.get());
    return true;
}

std::uint32_t NativeGles::BoundTextureForUploadTarget(std::uint32_t target) const {
    const auto pname = armr_texture_binding_pname_v1(target);
    GLint binding = 0;
    if (pname) {
        glGetIntegerv(pname, &binding);
        if (glGetError() != GL_NO_ERROR) return 0;
    }
    return static_cast<std::uint32_t>(binding);
}

// Called only after the actual driver's sub-image failed with INVALID_OPERATION.
// Never guess a missing level when a real definition or generated mip chain
// was observed. Query dimensions too when the backend supports that API.
bool NativeGles::CanDefineMissingTextureLevel(std::uint32_t texture,
                                               std::uint32_t target,
                                               std::int32_t level) {
    if (!armr_texture_has_v1(texture_objects_.get(),texture) ||
        !armr_texture_levels_may_define_v1(texture_levels_.get(),texture,target,level))
        return false;
    using Fn = void (APIENTRY*)(GLenum,GLint,GLenum,GLint*);
    const auto query = reinterpret_cast<Fn>(eglGetProcAddress("glGetTexLevelParameteriv"));
    if (query) {
        GLint width = 0, height = 0;
        query(target,level,0x1000 /*GL_TEXTURE_WIDTH*/,&width);
        const auto ew = glGetError();
        query(target,level,0x1001 /*GL_TEXTURE_HEIGHT*/,&height);
        const auto eh = glGetError();
        if ((!ew && width != 0) || (!eh && height != 0)) return false;
    }
    return true;
}

bool NativeGles::ActiveTexture(std::uint32_t texture, std::string* error) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glActiveTexture requires the owned current native GPU "
                 "context");
        return false;
    }
    ClearGlErrors();
    glActiveTexture(static_cast<GLenum>(texture));
    const auto e = glGetError();
    LatchGuestGlError(e);
    return true;
}

bool NativeGles::GenerateRenderObjects(bool framebuffer,std::uint64_t count,
                                       std::uint64_t output,std::string* error) {
    const char* op = framebuffer ? "glGenFramebuffers" : "glGenRenderbuffers";
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,std::string(op)+" requires the owned current native GPU context");
        return false;
    }
    if (count > 4096) {
        SetError(error,std::string(op)+" count is out of range");
        return false;
    }
    if (!count) return true;
    if (!output) {
        SetError(error,std::string(op)+" guest output is invalid");
        return false;
    }
    // The vertex-context lifetime tracker also covers deferred EGL context
    // destruction even if this context never uses a vertex array.
    if (framebuffer) (void)CurrentVertexContext();
    const auto scope = framebuffer ? FramebufferScope(eglGetCurrentContext()) : 0;
    std::lock_guard lock(render_names_mutex_);
    std::vector<GLuint> names(static_cast<std::size_t>(count));
    const auto discard = [&](const std::vector<GLuint>& ids) {
        if (framebuffer) glDeleteFramebuffers(static_cast<GLsizei>(ids.size()),ids.data());
        else glDeleteRenderbuffers(static_cast<GLsizei>(ids.size()),ids.data());
    };
    ClearGlErrors();
    if (framebuffer) glGenFramebuffers(static_cast<GLsizei>(count),names.data());
    else glGenRenderbuffers(static_cast<GLsizei>(count),names.data());
    if (!CheckGlCall(op,error)) {
        discard(names);
        return false;
    }
    if (!armr_render_names_register_v1(render_names_.get(),scope,names.data(),names.size())) {
        std::vector<GLuint> unowned;
        for (const auto name:names)
            if (name && !armr_render_names_has_v1(render_names_.get(),scope,name))
                unowned.push_back(name);
        discard(unowned);
        SetError(error,std::string(op)+" returned invalid object names");
        return false;
    }
    if (!memory_->Write(output,names.data(),names.size()*sizeof(GLuint))) {
        for (const auto name:names) armr_render_names_remove_v1(render_names_.get(),scope,name);
        discard(names);
        SetError(error,std::string(op)+" guest output is invalid");
        return false;
    }
    return true;
}
bool NativeGles::DeleteRenderObjects(bool framebuffer,std::uint64_t count,
                                     std::uint64_t input,std::string* error) {
    const char* op = framebuffer ? "glDeleteFramebuffers" : "glDeleteRenderbuffers";
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,std::string(op)+" requires the owned current native GPU context");
        return false;
    }
    if (count > 4096) {
        SetError(error,std::string(op)+" count is out of range");
        return false;
    }
    if (!count) return true;
    std::vector<GLuint> names(static_cast<std::size_t>(count));
    if (!input || !memory_->Read(input,names.data(),names.size()*sizeof(GLuint))) {
        SetError(error,std::string(op)+" guest input is invalid");
        return false;
    }
    const auto context = eglGetCurrentContext();
    const auto scope = framebuffer ? FramebufferScope(context) : 0;
    std::lock_guard lock(render_names_mutex_);
    std::sort(names.begin(),names.end());
    names.erase(std::unique(names.begin(),names.end()),names.end());
    names.erase(std::remove_if(names.begin(),names.end(),
        [&](GLuint name){return !armr_render_names_has_v1(render_names_.get(),scope,name);}),names.end());
    if (names.empty()) return true;
    ClearGlErrors();
    if (framebuffer) {
        glDeleteFramebuffers(static_cast<GLsizei>(names.size()),names.data());
        if(const GLuint alias=WindowDefault())for(const GLenum target:{0x8ca8u,0x8ca9u}){
          GLint bound=-1;glGetIntegerv(target==0x8ca8?0x8caa:GL_FRAMEBUFFER_BINDING,&bound);
          if(!bound)glBindFramebuffer(target,alias);
        }
    }
    else glDeleteRenderbuffers(static_cast<GLsizei>(names.size()),names.data());
    if (!CheckGlCall(op,error)) return false;
    for (const auto name:names) {
        armr_render_names_remove_v1(render_names_.get(),scope,name);
        if (framebuffer && name == screen_fbo_ && screen_fbo_context_ == context) {
            screen_fbo_ = 0;
            screen_fbo_context_ = EGL_NO_CONTEXT;
            screen_fbo_attached_ = false;
        }
    }
    return true;
}
bool NativeGles::GenerateRenderbuffers(std::uint64_t count,std::uint64_t output,std::string* error) {
    return GenerateRenderObjects(false,count,output,error);
}

bool NativeGles::BindRenderbuffer(std::uint32_t target,
                                  std::uint32_t renderbuffer,
                                  std::string* error) {
    constexpr std::uint32_t kGlRenderbuffer = 0x8d41;
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glBindRenderbuffer requires the owned current native GPU "
                 "context");
        return false;
    }
    if (target != kGlRenderbuffer) {
        SetError(error,
                 "native GLES glBindRenderbuffer target is not implemented: " +
                     std::to_string(target));
        return false;
    }
    std::lock_guard render_lock(render_names_mutex_);
    if (renderbuffer != 0 && !armr_render_names_has_v1(render_names_.get(),0,renderbuffer)) {
        SetError(error,
                 "native GLES glBindRenderbuffer renderbuffer is not owned");
        return false;
    }
    ClearGlErrors();
    glBindRenderbuffer(static_cast<GLenum>(target),
                       static_cast<GLuint>(renderbuffer));
    if (!CheckGlCall("glBindRenderbuffer", error)) return false;
    return true;
}

bool NativeGles::RenderbufferStorage(std::uint32_t target,
                                     std::uint32_t internal_format,
                                     std::int32_t width,
                                     std::int32_t height,
                                     std::string* error) {
    constexpr std::uint32_t kGlRenderbuffer = 0x8d41;
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glRenderbufferStorage requires the owned current native "
                 "GPU context");
        return false;
    }
    if (target != kGlRenderbuffer) {
        SetError(
            error,
            "native GLES glRenderbufferStorage target is not implemented: " +
                std::to_string(target));
        return false;
    }
    std::lock_guard render_lock(render_names_mutex_);
    std::uint32_t bound = 0;
    if (!ReadRenderBinding(GL_RENDERBUFFER_BINDING,&bound,error)) return false;
    if (!bound || !armr_render_names_has_v1(render_names_.get(),0,bound)) {
        SetError(error,"native GLES glRenderbufferStorage has no owned renderbuffer bound");
        return false;
    }
    // Width, height, color/depth/stencil format availability and maximum
    // dimensions are real capabilities of this driver and context.
    ClearGlErrors();
    glRenderbufferStorage(static_cast<GLenum>(target),
                          static_cast<GLenum>(internal_format),
                          static_cast<GLsizei>(width),
                          static_cast<GLsizei>(height));
    const auto e = glGetError();
    LatchGuestGlError(e);
    return true;
}

bool NativeGles::DeleteRenderbuffers(std::uint64_t count,std::uint64_t input,std::string* error) {
    return DeleteRenderObjects(false,count,input,error);
}
bool NativeGles::GenerateFramebuffers(std::uint64_t count,std::uint64_t output,std::string* error) {
    return GenerateRenderObjects(true,count,output,error);
}
bool NativeGles::BindFramebuffer(std::uint32_t target,
                                 std::uint32_t framebuffer,
                                 std::string* error) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(
            error,
            "glBindFramebuffer requires the owned current native GPU context");
        return false;
    }
    if (!armr_framebuffer_binding_pname_v1(target)) {
        SetError(
            error,
            "native GLES glBindFramebuffer target is not implemented: " +
                std::to_string(target));
        return false;
    }
    std::lock_guard render_lock(render_names_mutex_);
    const auto scope = FramebufferScope(eglGetCurrentContext());
    if (framebuffer != 0 && !armr_render_names_has_v1(render_names_.get(),scope,framebuffer)) {
        SetError(error,
                 "native GLES glBindFramebuffer framebuffer is not owned");
        return false;
    }
    ClearGlErrors();
    // The driver, including any ES2 framebuffer-blit extension, determines
    // whether this exact target is supported. Never bind both as a fallback.
    glBindFramebuffer(static_cast<GLenum>(target), framebuffer?static_cast<GLuint>(framebuffer):WindowDefault());
    const auto e = glGetError();
    LatchGuestGlError(e);
    return true;
}

bool NativeGles::FramebufferTexture2d(std::uint32_t target,
                                      std::uint32_t attachment,
                                      std::uint32_t texture_target,
                                      std::uint32_t texture,
                                      std::int32_t level,
                                      std::string* error) {
    constexpr std::uint32_t kGlFramebuffer = 0x8d40;
    constexpr std::uint32_t kGlReadFramebuffer = 0x8ca8;
    constexpr std::uint32_t kGlDrawFramebuffer = 0x8ca9;
    constexpr std::uint32_t kGlColorAttachment0 = 0x8ce0;
    constexpr std::uint32_t kGlDepthAttachment = 0x8d00;
    constexpr std::uint32_t kGlStencilAttachment = 0x8d20;
    constexpr std::uint32_t kGlDepthStencilAttachment = 0x821a;
    constexpr std::uint32_t kGlTexture2d = 0x0de1;
    constexpr std::uint32_t kGlCubeMapPositiveX = 0x8515;
    constexpr std::uint32_t kGlCubeMapNegativeZ = 0x851a;
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glFramebufferTexture2D requires the owned current native "
                 "GPU context");
        return false;
    }
    std::scoped_lock resource_lock(texture_mutex_,render_names_mutex_);
    const bool valid_target = target == kGlFramebuffer ||
                              target == kGlReadFramebuffer ||
                              target == kGlDrawFramebuffer;
    const bool valid_attachment =
        (attachment >= kGlColorAttachment0 && attachment < 0x8cf0) ||
        attachment == kGlDepthAttachment ||
        attachment == kGlStencilAttachment ||
        attachment == kGlDepthStencilAttachment;
    const bool valid_texture_target =
        texture_target == kGlTexture2d ||
        (texture_target >= kGlCubeMapPositiveX &&
         texture_target <= kGlCubeMapNegativeZ);
    if (!valid_target || !valid_attachment || !valid_texture_target ||
        level < 0 || level > 16) {
        SetError(error,
                 "native GLES glFramebufferTexture2D contract is not "
                 "implemented: target=" + std::to_string(target) +
                     " attachment=" + std::to_string(attachment) +
                     " textarget=" + std::to_string(texture_target) +
                     " level=" + std::to_string(level));
        return false;
    }
    std::uint32_t bound = 0;
    if (!ReadRenderBinding(armr_framebuffer_binding_pname_v1(target),&bound,error)) return false;
    const auto scope=FramebufferScope(eglGetCurrentContext());
    if (!bound || !armr_render_names_has_v1(render_names_.get(),scope,bound)) {
        SetError(error,"native GLES glFramebufferTexture2D has no owned framebuffer bound");
        return false;
    }
    if (texture != 0 && !armr_texture_has_v1(texture_objects_.get(),texture)) {
        SetError(error,
                 "native GLES glFramebufferTexture2D texture is not owned");
        return false;
    }
    ClearGlErrors();
    glFramebufferTexture2D(
        static_cast<GLenum>(target), static_cast<GLenum>(attachment),
        static_cast<GLenum>(texture_target), static_cast<GLuint>(texture),
        static_cast<GLint>(level));
    const bool ok = CheckGlCall("glFramebufferTexture2D", error);
    if (ok && TraceGuestGraphics()) {
        const GLenum status = glCheckFramebufferStatus(static_cast<GLenum>(target));
        const auto defined_count = armr_texture_levels_count_v1(texture_levels_.get(),texture);
        std::fprintf(stderr,
                     "ISOMR_FBO_ATTACH fbo=%u att=0x%x ttgt=0x%x tex=%u "
                     "lv=%d status=0x%x defined=%zu\n",
                     bound, attachment, texture_target, texture,
                     static_cast<int>(level), static_cast<int>(status),
                     defined_count);
        std::fflush(stderr);
    }
    return ok;
}

bool NativeGles::FramebufferRenderbuffer(std::uint32_t target,
                                         std::uint32_t attachment,
                                         std::uint32_t renderbuffer_target,
                                         std::uint32_t renderbuffer,
                                         std::string* error) {
    constexpr std::uint32_t kGlFramebuffer = 0x8d40;
    constexpr std::uint32_t kGlReadFramebuffer = 0x8ca8;
    constexpr std::uint32_t kGlDrawFramebuffer = 0x8ca9;
    constexpr std::uint32_t kGlRenderbuffer = 0x8d41;
    constexpr std::uint32_t kGlColorAttachment0 = 0x8ce0;
    constexpr std::uint32_t kGlDepthAttachment = 0x8d00;
    constexpr std::uint32_t kGlStencilAttachment = 0x8d20;
    constexpr std::uint32_t kGlDepthStencilAttachment = 0x821a;
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glFramebufferRenderbuffer requires the owned current "
                 "native GPU context");
        return false;
    }
    if(LogicalWindowBound(target)){LatchInvalidOperationError();return true;}
    if(LogicalWindowBound(target)){LatchInvalidOperationError();return true;}
    std::lock_guard render_lock(render_names_mutex_);
    const bool valid_target = target == kGlFramebuffer ||
                              target == kGlReadFramebuffer ||
                              target == kGlDrawFramebuffer;
    const bool valid_attachment =
        (attachment >= kGlColorAttachment0 && attachment < 0x8cf0) ||
        attachment == kGlDepthAttachment ||
        attachment == kGlStencilAttachment ||
        attachment == kGlDepthStencilAttachment;
    if (!valid_target || renderbuffer_target != kGlRenderbuffer ||
        !valid_attachment) {
        SetError(error,
                 "native GLES glFramebufferRenderbuffer contract is not "
                 "implemented: target=" + std::to_string(target) +
                     " attachment=" + std::to_string(attachment));
        return false;
    }
    std::uint32_t bound = 0;
    if (!ReadRenderBinding(armr_framebuffer_binding_pname_v1(target),&bound,error)) return false;
    const auto scope=FramebufferScope(eglGetCurrentContext());
    if (!bound || !armr_render_names_has_v1(render_names_.get(),scope,bound)) {
        SetError(error,"native GLES glFramebufferRenderbuffer has no owned framebuffer bound");
        return false;
    }
    if (renderbuffer != 0 && !armr_render_names_has_v1(render_names_.get(),0,renderbuffer)) {
        SetError(error,
                 "native GLES glFramebufferRenderbuffer renderbuffer is not "
                 "owned");
        return false;
    }
    ClearGlErrors();
    glFramebufferRenderbuffer(
        static_cast<GLenum>(target), static_cast<GLenum>(attachment),
        static_cast<GLenum>(renderbuffer_target),
        static_cast<GLuint>(renderbuffer));
    return CheckGlCall("glFramebufferRenderbuffer", error);
}

bool NativeGles::CheckFramebufferStatus(std::uint32_t target,
                                        std::uint64_t* result,
                                        std::string* error) {
    constexpr std::uint32_t kGlFramebuffer = 0x8d40;
    constexpr std::uint32_t kGlReadFramebuffer = 0x8ca8;
    constexpr std::uint32_t kGlDrawFramebuffer = 0x8ca9;
    if (!initialized_ || shutdown_ || !is_current() || result == nullptr) {
        SetError(error,
                 "glCheckFramebufferStatus requires the owned current "
                 "native GPU context and output");
        return false;
    }
    if (target != kGlFramebuffer && target != kGlReadFramebuffer &&
        target != kGlDrawFramebuffer) {
        SetError(error,
                 "native GLES glCheckFramebufferStatus target is not "
                 "implemented: " +
                     std::to_string(target));
        return false;
    }
    ClearGlErrors();
    const GLenum status = glCheckFramebufferStatus(static_cast<GLenum>(target));
    if (!CheckGlCall("glCheckFramebufferStatus", error)) return false;
    *result = static_cast<std::uint64_t>(status);
    return true;
}

bool NativeGles::DeleteFramebuffers(std::uint64_t count,std::uint64_t input,std::string* error) {
    return DeleteRenderObjects(true,count,input,error);
}

bool NativeGles::BindScreenTarget(std::string* error) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,"native GLES screen FBO bind requires the owned current context");
        return false;
    }
    std::lock_guard lock(render_names_mutex_);
    if (!screen_fbo_ || screen_fbo_context_ != eglGetCurrentContext()) {
        SetError(error,"native GLES screen FBO was never created in this context");
        return false;
    }
    ClearGlErrors();
    glBindFramebuffer(GL_FRAMEBUFFER,screen_fbo_);
    return CheckGlCall("bind screen FBO",error);
}
bool NativeGles::BindWindowTarget(std::string* error) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,"native GLES window bind requires the owned current context");
        return false;
    }
    ClearGlErrors();
    glBindFramebuffer(GL_FRAMEBUFFER,0);
    return CheckGlCall("bind window FBO",error);
}
std::uint32_t NativeGles::EnsureScreenFbo() {
    if (!initialized_ || shutdown_ || !is_current()) return 0;
    (void)CurrentVertexContext();
    const auto context=eglGetCurrentContext();
    std::lock_guard lock(render_names_mutex_);
    if (screen_fbo_) return screen_fbo_context_==context ? screen_fbo_ : 0;
    GLuint fbo=0;
    ClearGlErrors();
    glGenFramebuffers(1,&fbo);
    std::string sink;
    if (!CheckGlCall("screen fbo glGenFramebuffers",&sink) || !fbo) return 0;
    if (!armr_render_names_register_v1(render_names_.get(),FramebufferScope(context),&fbo,1)) {
        glDeleteFramebuffers(1,&fbo);
        return 0;
    }
    screen_fbo_=fbo;
    screen_fbo_context_=context;
    if (TraceGuestGraphics()) std::fprintf(stderr,"ISOMR_SCREEN_FBO created=%u\n",fbo);
    return screen_fbo_;
}

void NativeGles::EnsureDrawableViewport() {
    if (!initialized_ || shutdown_ || !is_current()) return;
    GLint viewport[4] = {0, 0, 0, 0};
    ClearGlErrors();
    glGetIntegerv(GL_VIEWPORT, viewport);
    ClearGlErrors();
    static std::size_t logged_observations = 0;
    if (TraceGuestGraphics() && logged_observations < 12) {
        ++logged_observations;
        std::fprintf(stderr,
                     "ISOMR_VIEWPORT_OBSERVE draw-entry=[%d %d %d %d] "
                     "surface=%dx%d\n",
                     viewport[0], viewport[1], viewport[2], viewport[3],
                     surface_width_, surface_height_);
        std::fflush(stderr);
    }
    if (viewport[2] > 0 && viewport[3] > 0) return;
    glViewport(0, 0, static_cast<GLsizei>(surface_width_),
               static_cast<GLsizei>(surface_height_));
    static std::size_t logged_restores = 0;
    if (TraceGuestGraphics() && logged_restores < 6) {
        ++logged_restores;
        std::fprintf(stderr,
                     "ISOMR_VIEWPORT_RESTORE degenerate=[%d %d %d %d] "
                     "fixed=%dx%d\n",
                     viewport[0], viewport[1], viewport[2], viewport[3],
                     surface_width_, surface_height_);
        std::fflush(stderr);
    }
}





bool NativeGles::SetCapability(std::uint32_t capability, bool enabled,
                               std::string* error) {
    const char* call_name = enabled ? "glEnable" : "glDisable";
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error, std::string(call_name) +
                            " requires the owned current native GPU context");
        return false;
    }
    // Always let the real driver process the capability. Some legacy
    // fixed-function toggles are optional under GLES2, but SCISSOR_TEST,
    // CULL_FACE, DEPTH_TEST and DITHER are core raster state, not no-ops.
    HarvestGuestGlErrors();
    if (enabled)
        glEnable(static_cast<GLenum>(capability));
    else
        glDisable(static_cast<GLenum>(capability));
    const auto e = glGetError();
    if (e == GL_NO_ERROR) return true;
    if (e == GL_INVALID_ENUM && armr_gles_legacy_capability_v1(capability)) {
        // No global mutable set shared by unrelated rendering threads.
        if (TraceGuestGraphics())
            std::fprintf(stderr,"ARMR_LEGACY_CAP unsupported=%x enabled=%d\n",
                         static_cast<unsigned>(capability),enabled?1:0);
        return true;
    }
    LatchGuestGlError(e);
    return true;
}



bool NativeGles::SetVertexAttributeArray(std::uint32_t index, bool enabled,
                                         std::string* error) {
    const char* call_name = enabled ? "glEnableVertexAttribArray"
                                    : "glDisableVertexAttribArray";
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error, std::string(call_name) +
                            " requires the owned current native GPU context");
        return false;
    }
    ClearGlErrors();
    if (enabled)
        glEnableVertexAttribArray(static_cast<GLuint>(index));
    else
        glDisableVertexAttribArray(static_cast<GLuint>(index));
    return CheckGlCall(call_name, error);
}

bool NativeGles::VertexAttributePointer(std::uint32_t index,
                                        std::int32_t size,
                                        std::uint32_t type, bool normalized,
                                        std::int32_t stride,
                                        std::uint64_t pointer,
                                        std::string* error, bool integer_attrib) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error, "vertex pointer requires the owned current native GPU context");
        return false;
    }
    if (size < 1 || size > 4) {
        SetError(error, "native GLES vertex pointer size is out of range");
        return false;
    }
    // Some drivers report INVALID_VALUE for a negative stride but still
    // mutate their array state. Reject before issuing the host call so the
    // last accepted native and guest layouts remain synchronized.
    if (stride < 0) {
        LatchInvalidValueError();
        return true;
    }
    GLint array_buffer = 0;
    ClearGlErrors();
    // GL_ARRAY_BUFFER_BINDING belongs to the current context, not to the engine.
    glGetIntegerv(GL_ARRAY_BUFFER_BINDING, &array_buffer);
    if (!CheckGlCall("vertex pointer buffer binding", error)) return false;
    const auto ctx = CurrentVertexContext();
    if (!array_buffer && ctx->vao && pointer) {
        LatchInvalidOperationError(); // non-default VAOs cannot hold client arrays
        return true;
    }
    // Never accept a nonzero client address outside the guest's readable
    // space. VBO offsets, including zero, deliberately bypass this check;
    // full indexed/instanced ranges are independently validated at draw time.
    std::uint8_t readable = 0;
    if (!array_buffer && pointer && !memory_->Read(pointer,&readable,sizeof(readable))) {
        SetError(error,"native GLES glVertexAttribPointer guest pointer is invalid");
        return false;
    }
    // Validate the format and capture the current VBO on the real driver.
    // A guest client address must never be cast to a native process pointer.
    const void* host = array_buffer ? reinterpret_cast<const void*>(
        static_cast<std::uintptr_t>(pointer)) : nullptr;
    if (integer_attrib) glVertexAttribIPointer(index, size, type, stride, host);
    else glVertexAttribPointer(index, size, type, normalized ? GL_TRUE : GL_FALSE, stride, host);
    const auto gl_error = glGetError();
    if (gl_error != GL_NO_ERROR) {
        LatchGuestGlError(gl_error);
        return true; // a rejected format must leave the last accepted state intact
    }
    armr_vertex_table_set_v1(ctx->table, ctx->vao, index,
        ArmrVertexAttrib{size, type, normalized ? 1u : 0u, stride, pointer,
                         array_buffer ? 1u : 0u, integer_attrib ? 1u : 0u});
    ctx->staging_by_vao[ctx->vao].erase(index); // host pointer was just replaced
    return true;
}

bool NativeGles::VertexAttribute4fv(std::uint32_t index,
                                    std::uint64_t values,
                                    std::string* error) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glVertexAttrib4fv requires the owned current native GPU "
                 "context");
        return false;
    }
    GLint maximum_attributes = 0;
    ClearGlErrors();
    glGetIntegerv(GL_MAX_VERTEX_ATTRIBS, &maximum_attributes);
    if (!CheckGlCall("glGetIntegerv(GL_MAX_VERTEX_ATTRIBS)", error))
        return false;
    if (maximum_attributes <= 0 ||
        index >= static_cast<std::uint32_t>(maximum_attributes)) {
        SetError(error, "native GLES glVertexAttrib4fv index is out of range");
        return false;
    }
    std::array<GLfloat, 4> host_values{};
    if (values == 0 ||
        !memory_->Read(values, host_values.data(), sizeof(host_values))) {
        SetError(error,
                 "native GLES glVertexAttrib4fv guest values are invalid");
        return false;
    }
    ClearGlErrors();
    glVertexAttrib4fv(static_cast<GLuint>(index), host_values.data());
    return CheckGlCall("glVertexAttrib4fv", error);
}

bool NativeGles::VertexAttribute2fv(std::uint32_t index,
                                    std::uint64_t values,
                                    std::string* error) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glVertexAttrib2fv requires the owned current native GPU "
                 "context");
        return false;
    }
    GLint maximum_attributes = 0;
    ClearGlErrors();
    glGetIntegerv(GL_MAX_VERTEX_ATTRIBS, &maximum_attributes);
    if (!CheckGlCall("glGetIntegerv(GL_MAX_VERTEX_ATTRIBS)", error))
        return false;
    if (maximum_attributes <= 0 ||
        index >= static_cast<std::uint32_t>(maximum_attributes)) {
        SetError(error, "native GLES glVertexAttrib2fv index is out of range");
        return false;
    }
    std::array<GLfloat, 2> host_values{};
    if (values == 0 ||
        !memory_->Read(values, host_values.data(), sizeof(host_values))) {
        SetError(error,
                 "native GLES glVertexAttrib2fv guest values are invalid");
        return false;
    }
    ClearGlErrors();
    glVertexAttrib2fv(static_cast<GLuint>(index), host_values.data());
    return CheckGlCall("glVertexAttrib2fv", error);
}

bool NativeGles::VertexAttribute3fv(std::uint32_t index,
                                    std::uint64_t values,
                                    std::string* error) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glVertexAttrib3fv requires the owned current native GPU "
                 "context");
        return false;
    }
    GLint maximum_attributes = 0;
    ClearGlErrors();
    glGetIntegerv(GL_MAX_VERTEX_ATTRIBS, &maximum_attributes);
    if (!CheckGlCall("glGetIntegerv(GL_MAX_VERTEX_ATTRIBS)", error))
        return false;
    if (maximum_attributes <= 0 ||
        index >= static_cast<std::uint32_t>(maximum_attributes)) {
        SetError(error, "native GLES glVertexAttrib3fv index is out of range");
        return false;
    }
    std::array<GLfloat, 3> host_values{};
    if (values == 0 ||
        !memory_->Read(values, host_values.data(), sizeof(host_values))) {
        SetError(error,
                 "native GLES glVertexAttrib3fv guest values are invalid");
        return false;
    }
    ClearGlErrors();
    glVertexAttrib3fv(static_cast<GLuint>(index), host_values.data());
    return CheckGlCall("glVertexAttrib3fv", error);
}

NativeGles::InactiveAttributeScope::~InactiveAttributeScope() { Restore(); }

bool NativeGles::InactiveAttributeScope::Disable(std::uint32_t attribute,
                                               std::string* error) {
    try {
        masked_.push_back(attribute);
    } catch (const std::bad_alloc&) {
        SetError(error, "native GLES draw inactive-attribute mask allocation failed");
        return false;
    }
    glDisableVertexAttribArray(static_cast<GLuint>(attribute));
    if (!CheckGlCall("glDisableVertexAttribArray(inactive draw input)", error)) {
        masked_.pop_back();
        return false;
    }
    return true;
}

void NativeGles::InactiveAttributeScope::Restore() {
    if (restored_) return;
    restored_ = true;
    for (const std::uint32_t attribute : masked_)
        glEnableVertexAttribArray(static_cast<GLuint>(attribute));
}

bool NativeGles::StageClientVertexAttributes(std::uint32_t program,std::uint32_t maximum_vertex,
                                             std::size_t initial_staging,
                                             std::string* error,
                                             std::uint32_t instances,
                                             InactiveAttributeScope* inactive_scope) {
    const auto ctx = CurrentVertexContext();
    auto& staging_by_index = ctx->staging_by_vao[ctx->vao];
    GLint maximum_attributes = 0;
    GLint array_buffer_binding = 0;
    ClearGlErrors();
    glGetIntegerv(GL_MAX_VERTEX_ATTRIBS, &maximum_attributes);
    glGetIntegerv(GL_ARRAY_BUFFER_BINDING, &array_buffer_binding);
    if (!CheckGlCall("client-attribute staging state query", error))
        return false;
    if (maximum_attributes <= 0) {
        SetError(error, "native GLES client-array staging has no attribute slots");
        return false;
    }

    GLint active_attribute_count = 0;
    GLint active_attribute_name_capacity = 0;
    ClearGlErrors();
    glGetProgramiv(static_cast<GLuint>(program), GL_ACTIVE_ATTRIBUTES,
                   &active_attribute_count);
    glGetProgramiv(static_cast<GLuint>(program),
                   GL_ACTIVE_ATTRIBUTE_MAX_LENGTH,
                   &active_attribute_name_capacity);
    if (!CheckGlCall("draw active-attribute query", error)) return false;
    if (active_attribute_count < 0 || active_attribute_name_capacity < 0 ||
        active_attribute_name_capacity > 4096 ||
        (active_attribute_count != 0 &&
         active_attribute_name_capacity == 0)) {
        SetError(error,
                 "native GLES draw active-attribute metadata is invalid");
        return false;
    }
    std::unordered_set<std::uint32_t> active_attribute_locations;
    bool active_locations_complete = true;
    std::vector<char> active_attribute_name(
        static_cast<std::size_t>(active_attribute_name_capacity));
    for (GLint active_index = 0; active_index < active_attribute_count;
         ++active_index) {
        GLsizei name_length = 0;
        GLint array_size = 0;
        GLenum active_type = 0;
        ClearGlErrors();
        glGetActiveAttrib(static_cast<GLuint>(program),
                          static_cast<GLuint>(active_index),
                          active_attribute_name_capacity, &name_length,
                          &array_size, &active_type,
                          active_attribute_name.data());
        if (!CheckGlCall("glGetActiveAttrib(draw)", error)) return false;
        if (name_length <= 0 ||
            name_length >= active_attribute_name_capacity ||
            array_size <= 0) {
            SetError(error,
                     "native GLES draw active-attribute entry is invalid");
            return false;
        }
        const GLint location = glGetAttribLocation(
            static_cast<GLuint>(program), active_attribute_name.data());
        if (!CheckGlCall("glGetAttribLocation(draw)", error)) return false;
        if (location < 0) {
            active_locations_complete = false;
            continue;
        }
        std::uint32_t columns = 0;
        switch (active_type) {
            // Scalar/vector active attribute types occupy one location.
            case 0x1406:  // GL_FLOAT
            case 0x1404:  // GL_INT
            case 0x1405:  // GL_UNSIGNED_INT
            case 0x8B50:  // GL_FLOAT_VEC2
            case 0x8B51:  // GL_FLOAT_VEC3
            case 0x8B52:  // GL_FLOAT_VEC4
            case 0x8B53:  // GL_INT_VEC2
            case 0x8B54:  // GL_INT_VEC3
            case 0x8B55:  // GL_INT_VEC4
            case 0x8B56:  // GL_BOOL
            case 0x8B57:  // GL_BOOL_VEC2
            case 0x8B58:  // GL_BOOL_VEC3
            case 0x8B59:  // GL_BOOL_VEC4
            case 0x8DC6:  // GL_UNSIGNED_INT_VEC2
            case 0x8DC7:  // GL_UNSIGNED_INT_VEC3
            case 0x8DC8:  // GL_UNSIGNED_INT_VEC4
                columns = 1;
                break;
            // A matrix consumes one consecutive location per column.
            case 0x8B5A:  // GL_FLOAT_MAT2
            case 0x8B65:  // GL_FLOAT_MAT2x3
            case 0x8B66:  // GL_FLOAT_MAT2x4
                columns = 2;
                break;
            case 0x8B5B:  // GL_FLOAT_MAT3
            case 0x8B67:  // GL_FLOAT_MAT3x2
            case 0x8B68:  // GL_FLOAT_MAT3x4
                columns = 3;
                break;
            case 0x8B5C:  // GL_FLOAT_MAT4
            case 0x8B69:  // GL_FLOAT_MAT4x2
            case 0x8B6A:  // GL_FLOAT_MAT4x3
                columns = 4;
                break;
            default:
                // Unknown matrix/extension metadata could cover more than
                // one location: conservatively mask nothing this draw.
                active_locations_complete = false;
                columns = 1;
                break;
        }
        const std::uint64_t occupied =
            static_cast<std::uint64_t>(array_size) * columns;
        if (occupied > static_cast<std::uint64_t>(maximum_attributes) ||
            static_cast<std::uint64_t>(location) + occupied >
                static_cast<std::uint64_t>(maximum_attributes)) {
            SetError(error,
                     "native GLES draw active-attribute locations are out of range");
            return false;
        }
        for (std::uint64_t offset = 0; offset < occupied; ++offset)
            active_attribute_locations.insert(
                static_cast<std::uint32_t>(location) +
                static_cast<std::uint32_t>(offset));
    }

    std::vector<std::pair<std::uint32_t, ArmrVertexAttrib>> enabled_attributes;
    std::size_t total_staging = initial_staging;
    for (GLint attribute = 0; attribute < maximum_attributes; ++attribute) {
        GLint enabled = GL_FALSE;
        ClearGlErrors();
        glGetVertexAttribiv(static_cast<GLuint>(attribute),
                            GL_VERTEX_ATTRIB_ARRAY_ENABLED, &enabled);
        if (!CheckGlCall("glGetVertexAttribiv", error)) return false;
        if (enabled == GL_FALSE) {
            continue;
        }
        const std::uint32_t checked_attribute =
            static_cast<std::uint32_t>(attribute);
        if (active_locations_complete &&
            !active_attribute_locations.contains(checked_attribute)) {
            ++inactive_enabled_attribute_skip_count_;
            if (!inactive_enabled_attribute_reported_) {
                std::fprintf(stderr,
                             "ISOMR_GLES_DRAW_FILTER reason=enabled-inactive-program attribute=%u program=%u\n",
                             checked_attribute, program);
                inactive_enabled_attribute_reported_ = true;
            }
            if (inactive_scope != nullptr &&
                !inactive_scope->Disable(checked_attribute, error))
                return false;
            continue;
        }
        ArmrVertexAttrib state{};
        if (!armr_vertex_table_get_v1(ctx->table, ctx->vao, checked_attribute, &state)) {
            SetError(error,
                     "native GLES draw enabled attribute has no recorded "
                     "pointer state");
            return false;
        }
        if (state.buffer_offset) {
            // The attribute references a bound buffer offset: the host
            // attribute already points at the right storage and must not
            // be repointed at staging memory.
            continue;
        }
        if (state.pointer == 0) {
            SetError(error,
                     "native GLES draw enabled attribute has no readable "
                     "guest pointer");
            return false;
        }
        GLint divisor = 0;
        if (ctx->used_divisor) {
            glGetVertexAttribiv(checked_attribute, 0x88fe /* ARRAY_DIVISOR */, &divisor);
            // The same process may also own an ES2-only context without instancing.
            const GLenum err = glGetError();
            if (err == GL_INVALID_ENUM) divisor = 0;
            else if (err != GL_NO_ERROR) {
                SetError(error, "native GLES draw vertex divisor query failed");
                return false;
            }
        }
        const std::size_t span = armr_client_attrib_span_v1(
            state.size, state.type, state.stride, maximum_vertex, instances,
            static_cast<std::uint32_t>(divisor), total_staging);
        if (!span) {
            SetError(error, "native GLES draw attribute format or staging range is invalid");
            return false;
        }
        total_staging += span;
        std::vector<std::uint8_t>& staging =
            staging_by_index[checked_attribute];
        try {
            staging.resize(span);
        } catch (const std::bad_alloc&) {
            SetError(error,
                     "native GLES draw staging allocation failed");
            return false;
        }
        if (!memory_->Read(state.pointer, staging.data(), staging.size())) {
            SetError(error,
                     "native GLES draw guest attribute is unreadable"
                     " attribute=" +
                         std::to_string(checked_attribute) +
                         " span=" + std::to_string(span) +
                         " max-vertex=" + std::to_string(maximum_vertex) +
                         " size=" + std::to_string(state.size) +
                         " type=" + std::to_string(state.type) +
                         " stride=" + std::to_string(state.stride) +
                         " point-range=" +
                         memory_->DescribeRange(state.pointer, 1) +
                         " span-range=" +
                         memory_->DescribeRange(state.pointer, span));
            return false;
        }
        if (TraceGuestGraphics()) {
            std::fprintf(stderr, "ARMR_STAGE attrib=%u bytes=%zu stride=%d size=%d type=%x\n",
                         checked_attribute, span, state.stride, state.size, state.type);
        }
        enabled_attributes.emplace_back(checked_attribute, state);
    }

    ClearGlErrors();
    // The binding at draw time need not match the binding when each pointer
    // was set. Client storage must be specified with ARRAY_BUFFER temporarily
    // unbound, while each VBO attribute retains its own captured binding.
    if (enabled_attributes.empty()) return true;
    if (array_buffer_binding != 0) {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        if (!CheckGlCall("client staging unbind", error)) return false;
    }
    for (const auto& [attribute, state] : enabled_attributes) {
        const std::vector<std::uint8_t>& staging =
            staging_by_index.at(attribute);
        if (state.integer_attrib)
            glVertexAttribIPointer(
                static_cast<GLuint>(attribute),
                static_cast<GLint>(state.size),
                static_cast<GLenum>(state.type),
                static_cast<GLsizei>(state.stride), staging.data());
        else
            glVertexAttribPointer(
                static_cast<GLuint>(attribute),
                static_cast<GLint>(state.size),
                static_cast<GLenum>(state.type),
                state.normalized ? GL_TRUE : GL_FALSE,
                static_cast<GLsizei>(state.stride), staging.data());
    }
    const bool staged = CheckGlCall("glVertexAttribPointer(draw staging)", error);
    if (array_buffer_binding != 0) {
        glBindBuffer(GL_ARRAY_BUFFER, static_cast<GLuint>(array_buffer_binding));
        if (!CheckGlCall("client staging binding restore", error)) return false;
    }
    return staged;
}

bool NativeGles::HasEnabledClientVertices() {
    const auto ctx = CurrentVertexContext();
    for (std::uint32_t i = armr_vertex_table_next_client_v1(ctx->table, ctx->vao, 0);
         i != UINT32_MAX; i = armr_vertex_table_next_client_v1(ctx->table, ctx->vao, i + 1)) {
        GLint enabled = GL_FALSE;
        glGetVertexAttribiv(i, GL_VERTEX_ATTRIB_ARRAY_ENABLED, &enabled);
        if (enabled) return true;
    }
    return false;
}

bool NativeGles::StageIndexedClientVertices(std::uint32_t program,std::uint32_t type, const std::uint8_t* indices,
                                            std::size_t index_bytes, std::int32_t base,
                                            std::uint32_t instances, std::uint32_t* maximum_vertex,
                                            std::string* error,
                                            InactiveAttributeScope* inactive_scope) {
    if (!index_bytes || !instances || !HasEnabledClientVertices()) return true;
    const auto restart = glIsEnabled(0x8d69 /* PRIMITIVE_RESTART_FIXED_INDEX */);
    const auto query_error = glGetError();
    if (query_error != GL_NO_ERROR && query_error != GL_INVALID_ENUM) {
        SetError(error, "native GLES fixed-restart query failed");
        return false;
    }
    const auto plan = armr_client_index_bound_v1(type, indices, index_bytes, base,
            query_error == GL_NO_ERROR && restart, maximum_vertex);
    if (plan < 0) {
        SetError(error, "native GLES client vertex index is out of range");
        return false;
    }
    return plan == 0 || StageClientVertexAttributes(program,*maximum_vertex, index_bytes, error,
                                                    instances, inactive_scope);
}

bool NativeGles::StageBoundElementClients(std::uint32_t program,std::uint32_t type, std::uint64_t offset,
                                          std::size_t bytes, std::int32_t base,
                                          std::uint32_t instances, std::string* error,
                                          InactiveAttributeScope* inactive_scope) {
    if (!bytes || !instances || !HasEnabledClientVertices()) return true;
    // Mixed storage: indices live on the driver but vertices can still live
    // in guest memory in the default VAO. Read only this draw's index range.
    GLint capacity = 0;
    glGetBufferParameteriv(GL_ELEMENT_ARRAY_BUFFER, GL_BUFFER_SIZE, &capacity);
    if (!CheckGlCall("element buffer size for client vertices", error)) return false;
    if (capacity < 0 || offset > static_cast<std::uint64_t>(capacity) ||
        bytes > static_cast<std::uint64_t>(capacity) - offset) {
        SetError(error, "element buffer range for client vertices is out of bounds");
        return false;
    }
    const auto* mapped = static_cast<const std::uint8_t*>(glMapBufferRange(
        GL_ELEMENT_ARRAY_BUFFER, static_cast<GLintptr>(offset),
        static_cast<GLsizeiptr>(bytes), 1 /* MAP_READ_BIT */));
    if (!CheckGlCall("element buffer map for client vertices", error) || !mapped) return false;
    // Do not issue the draw while the buffer is mapped.
    std::uint32_t highest = 0;
    const bool staged = StageIndexedClientVertices(program,type, mapped, bytes, base, instances,
                                                   &highest, error, inactive_scope);
    const auto intact = glUnmapBuffer(GL_ELEMENT_ARRAY_BUFFER);
    if (!CheckGlCall("element buffer unmap for client vertices", error) || !intact) return false;
    return staged;
}

void NativeGles::LatchDrawGlError(const char* name) {
    const GLenum host_error = glGetError();
    if (host_error == GL_NO_ERROR) return;
    LatchGuestGlError(host_error);
    GLint program = 0;
    GLint element_buffer = 0;
    GLint array_buffer = 0;
    GLint framebuffer = 0;
    GLint vao = 0;
    glGetIntegerv(GL_CURRENT_PROGRAM, &program);
    glGetIntegerv(0x8895 /*GL_ELEMENT_ARRAY_BUFFER_BINDING*/,
                  &element_buffer);
    glGetIntegerv(0x8894 /*GL_ARRAY_BUFFER_BINDING*/, &array_buffer);
    glGetIntegerv(0x8ca6 /*GL_DRAW_FRAMEBUFFER_BINDING*/, &framebuffer);
    glGetIntegerv(0x85b5 /*GL_VERTEX_ARRAY_BINDING*/, &vao);
    static std::size_t reported_draw_errors = 0;
    if (reported_draw_errors < 200) {
        ++reported_draw_errors;
        std::fprintf(
            stderr,
            "ISOMR_GLES_DRAW_ERROR name=%s err=0x%x ctx=%p program=%d elem=%d "
            "array=%d fbo=%d vao=%d draws=%zu\n",
            name, host_error, eglGetCurrentContext(), program, element_buffer,
            array_buffer, framebuffer, vao, draw_call_count_);
        std::fflush(stderr);
    }
    (void)glGetError();
}

void NativeGles::LatchInvalidOperationError() {
    LatchGuestGlError(0x0502 /*GL_INVALID_OPERATION*/);
}

void NativeGles::LatchInvalidValueError() {
    LatchGuestGlError(0x0501 /*GL_INVALID_VALUE*/);
}

bool NativeGles::DrawIndexedEs3(std::uint32_t mode, std::int32_t count,
                                std::uint32_t type, std::uint64_t indices,
                                std::optional<std::int32_t> instance_count,
                                bool has_base_vertex, std::int32_t base_vertex,
                                bool ranged, std::uint32_t range_start,
                                std::uint32_t range_end, const char* name,
                                std::string* error) {
    constexpr std::uint32_t kGlUnsignedByte = 0x1401;
    constexpr std::uint32_t kGlUnsignedShort = 0x1403;
    constexpr std::uint32_t kGlUnsignedInt = 0x1405;
    constexpr std::size_t kMaximumStaging = 64U * 1024U * 1024U;
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error, std::string(name) +
                            " requires an owned current context");
        return false;
    }
    ClearGlErrors();
    const auto program=CurrentVertexProgram();
    if (instance_count && *instance_count < 0) {
        LatchInvalidValueError();
        ++draw_call_count_;
        return true;
    }
    if (!program || !OwnsProgram(program) || count < 0 ||
        (ranged && range_end < range_start)) {
        LatchInvalidOperationError();
        ++draw_call_count_;
        return true;
    }
    std::size_t index_element_bytes = 0;
    if (type == kGlUnsignedByte)
        index_element_bytes = 1;
    else if (type == kGlUnsignedShort)
        index_element_bytes = 2;
    else if (type == kGlUnsignedInt)
        index_element_bytes = 4;
    else {
        SetError(error, std::string(name) +
                            " index type is not implemented: " +
                            std::to_string(type));
        return false;
    }
    const std::size_t checked_count = static_cast<std::size_t>(count);
    if (checked_count > kMaximumStaging / index_element_bytes) {
        SetError(error, std::string(name) + " index data is oversized");
        return false;
    }
    GLint element_buffer_binding = 0;
    ClearGlErrors();
    glGetIntegerv(GL_ELEMENT_ARRAY_BUFFER_BINDING, &element_buffer_binding);
    if (!CheckGlCall("draw-es3 state query", error)) return false;
    const auto invoke = [&](const void* host_indices) {
        const GLenum host_mode = static_cast<GLenum>(mode);
        const GLsizei host_count = static_cast<GLsizei>(count);
        const GLenum host_type = static_cast<GLenum>(type);
        if (ranged && has_base_vertex && instance_count) {
            SetError(error, std::string(name) +
                                " ranged instanced base-vertex draws are "
                                "not a GLES entry point");
            return false;
        }
        if (ranged && has_base_vertex)
            glDrawRangeElementsBaseVertex(host_mode, range_start, range_end,
                                          host_count, host_type, host_indices,
                                          base_vertex);
        else if (ranged)
            glDrawRangeElements(host_mode, range_start, range_end, host_count,
                                host_type, host_indices);
        else if (instance_count && has_base_vertex)
            glDrawElementsInstancedBaseVertex(
                host_mode, host_count, host_type, host_indices,
                *instance_count, base_vertex);
        else if (instance_count)
            glDrawElementsInstanced(host_mode, host_count, host_type,
                                    host_indices, *instance_count);
        else if (has_base_vertex)
            glDrawElementsBaseVertex(host_mode, host_count, host_type,
                                     host_indices, base_vertex);
        else
            glDrawElements(host_mode, host_count, host_type, host_indices);
        return true;
    };
    if (count == 0 || instance_count == 0) {
        // No vertices or indices can be consumed. Keep driver validation
        // (e.g. invalid mode/type) without reading any guest array data.
        if (!invoke(nullptr)) return false;
        LatchDrawGlError(name);
    } else if (element_buffer_binding != 0) {
        InactiveAttributeScope inactive_scope;
        if (!StageBoundElementClients(program,type, indices, checked_count * index_element_bytes,
                has_base_vertex ? base_vertex : 0, static_cast<std::uint32_t>(instance_count.value_or(1)),
                error, &inactive_scope)) return false;
        EnsureDrawableViewport();
        const void* host_indices = reinterpret_cast<const GLvoid*>(
            static_cast<std::uintptr_t>(indices));
        if (!invoke(host_indices)) return false;
        inactive_scope.Restore();
        LatchDrawGlError(name);
    } else {
        const std::size_t index_bytes =
            checked_count * index_element_bytes;
        std::vector<std::uint8_t> host_indices(index_bytes);
        if (index_bytes != 0 &&
            (indices == 0 ||
             !memory_->Read(indices, host_indices.data(),
                            host_indices.size()))) {
            SetError(error,
                     std::string(name) +
                         " guest indices are unreadable");
            return false;
        }
        InactiveAttributeScope inactive_scope;
        std::uint32_t maximum_vertex = 0;
        if (!StageIndexedClientVertices(program,type, host_indices.data(), index_bytes,
                has_base_vertex ? base_vertex : 0, static_cast<std::uint32_t>(instance_count.value_or(1)),
                &maximum_vertex, error, &inactive_scope)) return false;
        EnsureDrawableViewport();
        if (!invoke(host_indices.empty() ? nullptr : host_indices.data()))
            return false;
        inactive_scope.Restore();
        LatchDrawGlError(name);
    }
    ++draw_call_count_;
    return true;
}

bool NativeGles::DrawElements(std::uint32_t mode, std::int32_t count,
                              std::uint32_t type, std::uint64_t indices,
                              std::string* error) {
    constexpr std::uint32_t kGlUnsignedByte = 0x1401;
    constexpr std::uint32_t kGlUnsignedShort = 0x1403;
    constexpr std::uint32_t kGlUnsignedInt = 0x1405;
    constexpr std::size_t kMaximumStaging = 64U * 1024U * 1024U;
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glDrawElements requires an owned current context");
        return false;
    }
    ClearGlErrors();
    const auto program=CurrentVertexProgram();
    if (!program || !OwnsProgram(program)) {
        LatchInvalidOperationError();
        ++draw_call_count_;
        return true;
    }
    if (count < 0) {
        SetError(error, "native GLES glDrawElements count is out of range");
        return false;
    }

    std::size_t index_element_bytes = 0;
    if (type == kGlUnsignedByte)
        index_element_bytes = 1;
    else if (type == kGlUnsignedShort)
        index_element_bytes = 2;
    else if (type == kGlUnsignedInt)
        index_element_bytes = 4;
    else {
        SetError(error,
                 "native GLES glDrawElements index type is not implemented: " +
                     std::to_string(type));
        return false;
    }
    const std::size_t checked_count = static_cast<std::size_t>(count);
    if (checked_count > kMaximumStaging / index_element_bytes) {
        SetError(error,
                 "native GLES glDrawElements index data is oversized");
        return false;
    }
    if (checked_count == 0) {
        ClearGlErrors();
        glDrawElements(static_cast<GLenum>(mode), 0,
                       static_cast<GLenum>(type), nullptr);
        LatchDrawGlError("glDrawElements(count=0)");
        ++draw_call_count_;
        return true;
    }
    // Highest referenced vertex index, computed only for the client-index
    // path where the index array is readable. 0 for server-side draws.
    std::uint32_t maximum_vertex = 0;
    // Decide whether `indices` is a guest client-memory pointer or a byte
    // offset into a bound GL_ELEMENT_ARRAY_BUFFER before touching it. A bound
    // element buffer (the common VAO/VBO draw path) means indices is an
    // offset; reading it as a guest address would fault.
    GLint element_buffer_binding = 0;
    ClearGlErrors();
    glGetIntegerv(GL_ELEMENT_ARRAY_BUFFER_BINDING,
                  &element_buffer_binding);
    if (!CheckGlCall("glDrawElements state query", error)) return false;
    if (element_buffer_binding != 0) {
        InactiveAttributeScope inactive_scope;
        if (!StageBoundElementClients(program,type, indices, checked_count * index_element_bytes,
                                      0, 1, error, &inactive_scope)) return false;
        EnsureDrawableViewport();
        glDrawElements(static_cast<GLenum>(mode), static_cast<GLsizei>(count),
                       static_cast<GLenum>(type),
                       reinterpret_cast<const GLvoid*>(
                           static_cast<std::uintptr_t>(indices)));
        inactive_scope.Restore();
        LatchDrawGlError("glDrawElements");
    } else {
        const std::size_t index_bytes =
            checked_count * index_element_bytes;
        std::vector<std::uint8_t> host_indices(index_bytes);
        if (index_bytes != 0 &&
            (indices == 0 ||
             !memory_->Read(indices, host_indices.data(),
                            host_indices.size()))) {
            SetError(error,
                     "native GLES glDrawElements guest indices are unreadable");
            return false;
        }

        InactiveAttributeScope inactive_scope;
        if (!StageIndexedClientVertices(program,type, host_indices.data(), index_bytes, 0, 1,
                                        &maximum_vertex, error, &inactive_scope)) return false;
        EnsureDrawableViewport();
        glDrawElements(static_cast<GLenum>(mode),
                       static_cast<GLsizei>(count),
                       static_cast<GLenum>(type),
                       host_indices.empty() ? nullptr
                                            : host_indices.data());
        inactive_scope.Restore();
        LatchDrawGlError("glDrawElements");
    }

    ++draw_call_count_;
    bool draw_capture_requested = false;
    if (!draw_capture_written_ && count > 0 &&
        !DrawCaptureRequested(&draw_capture_requested, error))
        return false;
    if (!draw_capture_written_ && count > 0 && draw_capture_requested) {
        constexpr std::size_t kChannels = 4;
        constexpr std::size_t kMaximumReadback = 64U * 1024U * 1024U;
        const std::size_t checked_width =
            static_cast<std::size_t>(surface_width_);
        const std::size_t checked_height =
            static_cast<std::size_t>(surface_height_);
        if (surface_width_ <= 0 || surface_height_ <= 0 ||
            checked_width > kMaximumReadback / kChannels ||
            checked_height >
                kMaximumReadback / (checked_width * kChannels)) {
            SetError(error,
                     "native GLES draw probe surface is out of range");
            return false;
        }
        std::vector<std::uint8_t> pixels;
        try {
            pixels.resize(checked_width * checked_height * kChannels);
        } catch (const std::bad_alloc&) {
            SetError(error,
                     "native GLES draw probe allocation failed");
            return false;
        }
        gles_detail::ReadFramebufferScope capture_read;
        gles_detail::TightReadback capture_pack;
        HarvestGuestGlErrors();
        std::uint32_t before_read=0;
        const bool prepared=capture_read.Begin(bound_framebuffer(),before_read) &&
                            capture_pack.Begin(before_read);
        LatchGuestGlError(before_read);
        if (!prepared) {
            SetError(error, "native GLES draw capture could not isolate pixel-pack state");
            return false;
        }
        ClearGlErrors();
        glReadPixels(0, 0, static_cast<GLsizei>(surface_width_),
                     static_cast<GLsizei>(surface_height_), GL_RGBA,
                     GL_UNSIGNED_BYTE, pixels.data());
        if (!CheckGlCall("glReadPixels(draw probe)", error)) return false;
        ++draw_readback_count_;
        std::size_t lit = 0;
        std::size_t nonzero_alpha = 0;
        std::uint32_t maximum_rgb = 0;
        for (std::size_t pixel = 0; pixel < pixels.size();
             pixel += kChannels) {
            const std::uint32_t rgb =
                static_cast<std::uint32_t>(pixels[pixel]) +
                static_cast<std::uint32_t>(pixels[pixel + 1]) +
                static_cast<std::uint32_t>(pixels[pixel + 2]);
            if (rgb > 12U) ++lit;
            if (pixels[pixel + 3] != 0) ++nonzero_alpha;
            if (rgb > maximum_rgb) maximum_rgb = rgb;
        }
        if (lit != 0 && !draw_capture_written_) {
            if (!CaptureRequestedFrame(L"ISOMR_DRAW_CAPTURE_BMP",
                                       "first-lit-draw", pixels,
                                       checked_width, checked_height, error))
                return false;
            draw_capture_written_ = true;
        }
        if (draw_call_count_ <= 24 || lit != 0 ||
            (draw_call_count_ % 997) == 0) {
            GLint current_program = 0;
            GLint linked = GL_FALSE;
            GLint viewport[4]{};
            GLint scissor[4]{};
            GLint depth_function = 0;
            GLfloat depth_range[2]{};
            GLint blend_source_rgb = 0;
            GLint blend_destination_rgb = 0;
            GLint blend_equation_rgb = 0;
            GLboolean color_mask[4]{};
            GLboolean depth_mask = GL_FALSE;
            ClearGlErrors();
            glGetIntegerv(GL_CURRENT_PROGRAM, &current_program);
            if (current_program > 0)
                glGetProgramiv(static_cast<GLuint>(current_program),
                               GL_LINK_STATUS, &linked);
            glGetIntegerv(GL_VIEWPORT, viewport);
            glGetIntegerv(GL_SCISSOR_BOX, scissor);
            glGetIntegerv(GL_DEPTH_FUNC, &depth_function);
            glGetFloatv(GL_DEPTH_RANGE, depth_range);
            glGetIntegerv(GL_BLEND_SRC_RGB, &blend_source_rgb);
            glGetIntegerv(GL_BLEND_DST_RGB, &blend_destination_rgb);
            glGetIntegerv(GL_BLEND_EQUATION_RGB, &blend_equation_rgb);
            glGetBooleanv(GL_COLOR_WRITEMASK, color_mask);
            glGetBooleanv(GL_DEPTH_WRITEMASK, &depth_mask);
            const GLboolean blend = glIsEnabled(GL_BLEND);
            const GLboolean depth_test = glIsEnabled(GL_DEPTH_TEST);
            const GLboolean cull_face = glIsEnabled(GL_CULL_FACE);
            const GLboolean scissor_test = glIsEnabled(GL_SCISSOR_TEST);
            const GLenum framebuffer_status =
                glCheckFramebufferStatus(GL_FRAMEBUFFER);
            const GLenum diagnostic_error = glGetError();
            GLint active_unit = 0;
            glGetIntegerv(GL_ACTIVE_TEXTURE,&active_unit);
            const auto bound_texture = BoundTextureForUploadTarget(GL_TEXTURE_2D);
            std::printf(
                "ISOMR_DRAW_PROBE source=guest-draw kind=elements call=%zu "
                "width=%d height=%d sampled=%zu lit=%zu alpha=%zu max-rgb=%u "
                "mode=%u count=%d type=%u max-vertex=%u attributes=%zu "
                "program=%d linked=%d framebuffer=%u framebuffer-status=%u "
                "viewport=%d,%d,%d,%d scissor=%d,%d,%d,%d "
                "color-mask=%u,%u,%u,%u depth-mask=%u blend=%u depth=%u "
                "depth-func=%d depth-range=%.3f,%.3f blend-rgb=%d,%d,%d "
                "cull=%u scissor-test=%u texture-unit=%u texture2d=%u "
                "query-error=%u\n",
                draw_call_count_, surface_width_, surface_height_,
                checked_width * checked_height, lit, nonzero_alpha,
                maximum_rgb, mode, count, type, maximum_vertex,
                vertex_attribute_pointer_count(),
                current_program, linked,
                bound_framebuffer(),
                static_cast<unsigned int>(framebuffer_status), viewport[0],
                viewport[1], viewport[2], viewport[3], scissor[0], scissor[1],
                scissor[2], scissor[3],
                static_cast<unsigned int>(color_mask[0]),
                static_cast<unsigned int>(color_mask[1]),
                static_cast<unsigned int>(color_mask[2]),
                static_cast<unsigned int>(color_mask[3]),
                static_cast<unsigned int>(depth_mask),
                static_cast<unsigned int>(blend),
                static_cast<unsigned int>(depth_test),
                depth_function, static_cast<double>(depth_range[0]),
                static_cast<double>(depth_range[1]), blend_source_rgb,
                blend_destination_rgb, blend_equation_rgb,
                static_cast<unsigned int>(cull_face),
                static_cast<unsigned int>(scissor_test),
                static_cast<unsigned int>(active_unit >= GL_TEXTURE0 ? active_unit-GL_TEXTURE0 : 0),
                bound_texture,
                static_cast<unsigned int>(diagnostic_error));
        }
    }
    return true;
}

bool NativeGles::PixelStore(std::uint32_t name, std::int32_t value,
                            std::string* error) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glPixelStorei requires the owned current native GPU context");
        return false;
    }
    if (const auto e = armr_gles_store_value_error_v1(name, value); e != 0) {
        LatchGuestGlError(e);
        return true;
    }
    ClearGlErrors();
    glPixelStorei(static_cast<GLenum>(name), static_cast<GLint>(value));
    const GLenum store_error = glGetError();
    if (store_error != GL_NO_ERROR) {
        // Record the error for the caller's glGetError and report success;
        // an unsupported pname is a soft failure, not a dispatch abort.
        LatchGuestGlError(store_error);
        return true;
    }
    return true;
}

bool NativeGles::TexImage2d(std::uint32_t target, std::int32_t level,
                            std::int32_t internal_format,
                            std::int32_t width, std::int32_t height,
                            std::int32_t border, std::uint32_t format,
                            std::uint32_t type,
                            std::uint64_t stack_pointer,
                            std::string* error) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,"glTexImage2D requires the owned current native GPU context");
        return false;
    }
    std::lock_guard texture_lock(texture_mutex_);
    if (!(target==GL_TEXTURE_2D || (target>=0x8515 && target<=0x851a))) {
        LatchGuestGlError(GL_INVALID_ENUM);
        return true;
    }
    const auto texture=BoundTextureForUploadTarget(target);
    if (texture==0||!armr_texture_has_v1(texture_objects_.get(),texture)) {
        SetError(error,"native GLES glTexImage2D has no owned texture bound");
        return false;
    }
    if(level<0||width<0||height<0||border!=0) {
        LatchInvalidValueError();
        return true;
    }
    std::uint64_t guest=0;
    if(!stack_pointer||!memory_->Read(stack_pointer,&guest,sizeof(guest))) {
        SetError(error,"native GLES glTexImage2D stack argument is unreadable");
        return false;
    }
    const ArmrUnpack3dV1 shape{width,height,1,format,type,4,0,0,0,0,0};
    ClearGlErrors();
    std::uint32_t operation_error=0;
    const auto status=RunTextureUpload(memory_,shape,false,true,guest,operation_error,
        [&](const void* pixels,const std::uint8_t*,std::size_t n,bool pbo) {
            LogTextureUpload("teximage",texture,level,width,height,format,type,n,pbo);
            glTexImage2D(target,level,armr_gles_internal_format_v1(internal_format),
                         width,height,border,format,type,pixels);
            return glGetError();
        });
    if(status==GL_NO_ERROR)
        armr_texture_levels_define_v1(texture_levels_.get(),texture,target,level,width,height);
    const bool ok=FinishTextureUpload("glTexImage2D",status,operation_error,error);
    LatchGuestGlError(operation_error);
    return ok;
}

bool NativeGles::TexSubImage2d(std::uint32_t target,std::int32_t level,
                               std::int32_t x_offset,std::int32_t y_offset,
                               std::int32_t width,std::int32_t height,
                               std::uint32_t format,std::uint32_t type,
                               std::uint64_t stack_pointer,std::string* error) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,"glTexSubImage2D requires the owned current native GPU context");
        return false;
    }
    std::lock_guard texture_lock(texture_mutex_);
    if (!(target==GL_TEXTURE_2D || (target>=0x8515 && target<=0x851a))) {
        LatchGuestGlError(GL_INVALID_ENUM);
        return true;
    }
    const auto texture=BoundTextureForUploadTarget(target);
    if(texture==0||!armr_texture_has_v1(texture_objects_.get(),texture)) {
        SetError(error,"native GLES glTexSubImage2D has no owned texture bound");
        return false;
    }
    const auto right=static_cast<std::int64_t>(x_offset)+width;
    const auto bottom=static_cast<std::int64_t>(y_offset)+height;
    if(level<0||x_offset<0||y_offset<0||width<0||height<0||right>INT32_MAX||bottom>INT32_MAX) {
        LatchInvalidValueError();return true;
    }
    std::uint64_t guest=0;
    if(!stack_pointer||!memory_->Read(stack_pointer,&guest,sizeof(guest))) {
        SetError(error,"native GLES glTexSubImage2D stack argument is unreadable");
        return false;
    }
    const ArmrUnpack3dV1 shape{width,height,1,format,type,4,0,0,0,0,0};
    ClearGlErrors();
    std::uint32_t operation_error=0;
    const auto status=RunTextureUpload(memory_,shape,false,false,guest,operation_error,
        [&](const void* pixels,const std::uint8_t*,std::size_t n,bool pbo) -> std::uint32_t {
            LogTextureUpload("texsub",texture,level,width,height,format,type,n,pbo);
            glTexSubImage2D(target,level,x_offset,y_offset,width,height,format,type,pixels);
            const auto sub_error = glGetError();
            if(sub_error != GL_INVALID_OPERATION || !width || !height ||
                !CanDefineMissingTextureLevel(texture,target,level))
                return sub_error;
            // A missing level workaround is allowed only after the real
            // driver rejected the upload. Existing copied/generated mipmaps
            // must never be resized to the bounds of a small sub-upload.
            GLint buffer=0;
            if(pbo) {
                glGetIntegerv(0x88ef,&buffer);
                if(const auto e=glGetError();e!=GL_NO_ERROR)return e;
                glBindBuffer(0x88ec,0);
                if(const auto e=glGetError();e!=GL_NO_ERROR)return e;
            }
            glTexImage2D(target,level,armr_gles_implicit_format_v1(format,type),
                         static_cast<GLsizei>(right),static_cast<GLsizei>(bottom),0,format,type,nullptr);
            const auto allocation=glGetError();
            if(!allocation) armr_texture_levels_define_v1(texture_levels_.get(),texture,target,
                                  level,static_cast<GLsizei>(right),static_cast<GLsizei>(bottom));
            if(pbo)glBindBuffer(0x88ec,static_cast<GLuint>(buffer));
            const auto restored=glGetError();
            if(allocation!=GL_NO_ERROR)return allocation;
            if(restored!=GL_NO_ERROR)return restored;
            glTexSubImage2D(target,level,x_offset,y_offset,width,height,format,type,pixels);
            return glGetError();
        });
    const bool ok=FinishTextureUpload("glTexSubImage2D",status,operation_error,error);
    LatchGuestGlError(operation_error);
    return ok;
}

bool NativeGles::CreateShader(std::uint32_t type, std::uint64_t* result,
                              std::string* error) {
    if (result == nullptr) {
        SetError(error, "native GLES glCreateShader result is null");
        return false;
    }
    *result = 0;
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glCreateShader requires the owned current native GPU context");
        return false;
    }
    std::lock_guard lock(shader_objects_mutex_);
    ClearGlErrors();
    const GLuint shader = glCreateShader(static_cast<GLenum>(type));
    const auto e=glGetError();
    if (!shader || e) {
        SetError(error,"native GLES glCreateShader type is invalid or unsupported: "+std::to_string(type)+
                       " (GL error "+std::to_string(e)+")");
        return false;
    }
    if (!armr_shader_objects_register_v1(shader_objects_.get(),ARMR_SHADER_OBJECT,shader)) {
        SetError(error,"host glCreateShader returned a duplicate name");
        return false;
    }
    *result = shader;
    return true;
}

bool NativeGles::ShaderSource(std::uint32_t shader, std::int32_t count,
                              std::uint64_t strings,
                              std::uint64_t lengths,
                              std::string* error) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glShaderSource requires the owned current native GPU context");
        return false;
    }
    if (!OwnsShader(shader)) {
        SetError(error, "native GLES glShaderSource shader is not owned");
        return false;
    }
    // Negative count is an ordinary GLES error: leave this shader's
    // existing source intact and let the guest handle glGetError().
    if (count < 0) { LatchInvalidValueError(); return true; }
    struct Context { NativeGles* self; std::string* error; } context{this,error};
    const auto status=armr_shader_source_v1(shader,count,strings,lengths,&context,
        [](void* p,std::uint64_t a,void* dest,std::size_t n) noexcept -> std::int32_t {
            try { return static_cast<Context*>(p)->self->memory_->Read(a,dest,n); }
            catch(...) { return 0; }
        },
        [](void* p,std::uint64_t a,std::size_t n,std::uint64_t* length) noexcept -> std::int32_t {
            auto* ctx=static_cast<Context*>(p);
            try { return ctx->self->memory_->BoundedStringLength(a,n,length,ctx->error); }
            catch(...) { return 0; }
        },
        [](void* p,std::uint32_t name,std::int32_t n,const char* const* ptrs,
           const std::int32_t* lens,std::size_t bytes) noexcept -> std::int32_t {
            auto* ctx=static_cast<Context*>(p);
            try {
                if (TraceGuestGraphics())
                    std::fprintf(stderr,"ARMR_SHADER_SOURCE shader=%u pieces=%d bytes=%zu\n",name,n,bytes);
                ClearGlErrors();glShaderSource(name,n,ptrs,lens);
                return CheckGlCall("glShaderSource",ctx->error);
            } catch(...) { return 0; }
        });
    if (status==ARMR_SRC_OK) return true;
    if (status==ARMR_SRC_DRIVER || status==ARMR_SRC_SCAN) return false;
    static constexpr const char* issues[]={"","count is out of range","guest string array is unreadable",
        "guest length array is unreadable","guest string is null","source exceeds its bound",
        "guest source bytes are unreadable","allocation failed"};
    SetError(error,std::string("native GLES glShaderSource ")+(status<8?issues[status]:"could not stage source"));
    return false;
}

bool NativeGles::CompileShader(std::uint32_t shader, std::string* error) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glCompileShader requires the owned current native GPU context");
        return false;
    }
    if (!OwnsShader(shader)) {
        SetError(error, "native GLES glCompileShader shader is not owned");
        return false;
    }
    ClearGlErrors();
    glCompileShader(static_cast<GLuint>(shader));
    return CheckGlCall("glCompileShader", error);
}

bool NativeGles::GetShaderInteger(std::uint32_t shader, std::uint32_t name,
                                  std::uint64_t output,
                                  std::string* error) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glGetShaderiv requires the owned current native GPU context");
        return false;
    }
    if (!OwnsShader(shader)) {
        SetError(error, "native GLES glGetShaderiv shader is not owned");
        return false;
    }
    // Pass query pnames through to the host; an unknown enum becomes a
    // recoverable GL_INVALID_ENUM the guest reads via glGetError.
    GLint value = 0;
    ClearGlErrors();
    glGetShaderiv(static_cast<GLuint>(shader), static_cast<GLenum>(name),
                  &value);
    const GLenum host_error = glGetError();
    if (host_error != GL_NO_ERROR) {
        LatchGuestGlError(static_cast<std::uint32_t>(host_error));
        value = 0;
    }
    const std::int32_t guest_value = value;
    if (output == 0 ||
        !memory_->Write(output, &guest_value, sizeof(guest_value))) {
        SetError(error, "native GLES glGetShaderiv guest output is invalid");
        return false;
    }
    return true;
}

bool NativeGles::GetShaderText(ShaderText kind, std::uint32_t object, std::int32_t size,
                               std::uint64_t length_out, std::uint64_t text_out, std::string* error) {
    const bool program=kind==ShaderText::LinkerLog;
    const char* op=kind==ShaderText::Source?"glGetShaderSource":program?"glGetProgramInfoLog":"glGetShaderInfoLog";
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,std::string(op)+" requires the owned current native GPU context");
        return false;
    }
    // A guest cannot use this path to query an unrelated host GL name.
    if (!(program?OwnsProgram(object):OwnsShader(object))) {
        if (program?OwnsShader(object):OwnsProgram(object)) LatchGuestGlError(GL_INVALID_OPERATION);
        else LatchInvalidValueError();
        return true;
    }
    if (size<0) { LatchInvalidValueError(); return true; }
    GLint available=0;
    if(size>0) {
        ClearGlErrors();
        if(program) glGetProgramiv(object,GL_INFO_LOG_LENGTH,&available);
        else glGetShaderiv(object,kind==ShaderText::Source?GL_SHADER_SOURCE_LENGTH:GL_INFO_LOG_LENGTH,&available);
        if(!CheckGlCall(op,error)) return false;
    }
    struct Context { NativeGles* self; ShaderText kind; GLuint name; const char* op; std::string* error; };
    Context ctx{this,kind,object,op,error};
    const auto status=armr_shader_text_v1(size,available,kind==ShaderText::Source?(16U<<20)+1:(1U<<20),
        length_out,text_out,&ctx,
        [](void* p,std::uint64_t a,const void* src,std::size_t n) noexcept -> std::int32_t {
            try { return static_cast<Context*>(p)->self->memory_->Write(a,src,n); } catch(...) { return 0; }
        },
        [](void* p,std::int32_t count,char* dst,std::int32_t* length) noexcept -> std::int32_t {
            auto* c=static_cast<Context*>(p);
            try {
                ClearGlErrors();
                switch(c->kind) {
                    case ShaderText::Source: glGetShaderSource(c->name,count,length,dst); break;
                    case ShaderText::CompilerLog: glGetShaderInfoLog(c->name,count,length,dst); break;
                    case ShaderText::LinkerLog: glGetProgramInfoLog(c->name,count,length,dst); break;
                }
                return CheckGlCall(c->op,c->error);
            } catch(...) { return 0; }
        });
    if(status==0) return true;
    if(status!=ARMR_SRC_DRIVER || !error || error->empty())
        SetError(error,std::string(op)+" could not retrieve bounded driver text (status "+std::to_string(status)+")");
    return false;
}

bool NativeGles::DeleteShader(std::uint32_t shader,std::string* error) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,"glDeleteShader requires the owned current native GPU context");
        return false;
    }
    std::lock_guard lock(shader_objects_mutex_);
    if (!OwnsShader(shader)) {
        SetError(error,"native GLES glDeleteShader shader is not owned");
        return false;
    }
    if (armr_shader_objects_state_v1(shader_objects_.get(),ARMR_SHADER_OBJECT,shader)==2) return true;
    ClearGlErrors();
    glDeleteShader(shader);
    if (!CheckGlCall("glDeleteShader",error)) return false;
    armr_shader_objects_pending_v1(shader_objects_.get(),ARMR_SHADER_OBJECT,shader);
    (void)RetireShaderObjectLocked(ARMR_SHADER_OBJECT,shader);
    return true;
}

bool NativeGles::ResolveVaoTrampolines(
    const Aarch64ImportRegistry* registry, std::string* error) {
    if (vao_slots_.size() != vao_trampoline_targets_.size()) {
        SetError(error, "native GLES VAO slot registration is incomplete");
        return false;
    }
    for (std::size_t index = 0; index < vao_slots_.size(); ++index) {
        const std::optional<std::uint64_t> callable =
            registry->ResolveCallable(vao_trampoline_targets_[index]);
        if (!callable) {
            SetError(error,
                     "native GLES VAO trampoline missing for " +
                         vao_trampoline_targets_[index]);
            return false;
        }
        std::fprintf(stderr,
                     "ISOMR_VAO_SLOT %s slot=%llx trampoline=%llx\n",
                     vao_trampoline_targets_[index].c_str(),
                     static_cast<unsigned long long>(vao_slots_[index]),
                     static_cast<unsigned long long>(*callable));
        if (!heap_->Write(vao_slots_[index], &*callable,
                          sizeof(*callable))) {
            SetError(error, "native GLES VAO trampoline slot write failed");
            return false;
        }
    }
    return true;
}

bool NativeGles::GetProcAddress(const Aarch64ImportRegistry* registry,
                                std::uint64_t name,
                                std::uint64_t* result,
                                std::string* error) {
    constexpr std::uint64_t kMaximumNameLength = 1024;
    if (registry == nullptr || result == nullptr) {
        SetError(error, "native GLES eglGetProcAddress state is invalid");
        return false;
    }
    *result = 0;
    // eglGetProcAddress must work before a context is current: Unity's loader
    // resolves egl*/gl* entry points before (and independently of) binding one.
    if (!initialized_ || shutdown_) {
        SetError(error,
                 "eglGetProcAddress requires the initialized native GPU");
        return false;
    }
    if (name == 0) {
        SetError(error,
                 "native GLES eglGetProcAddress guest name is invalid");
        return false;
    }
    std::uint64_t name_length = 0;
    if (!memory_->BoundedStringLength(name, kMaximumNameLength,
                                      &name_length, error))
        return false;
    if (name_length == kMaximumNameLength) {
        SetError(error,
                 "native GLES eglGetProcAddress guest name exceeds its bound");
        return false;
    }
    std::string function_name(static_cast<std::size_t>(name_length), '\0');
    if (name_length != 0 &&
        !memory_->Read(name, function_name.data(), function_name.size())) {
        SetError(error,
                 "native GLES eglGetProcAddress guest name is unreadable");
        return false;
    }
    // A guest may resolve procedures before any context is current. Once
    // one is current, don't advertise this core ES3.1 family on an older
    // driver, even if EGL returns a non-null generic dispatch stub.
    if ((IsComputeCoreName(function_name) || IsProgramUniformName(function_name) ||
         IsPipelineCoreName(function_name)) &&
        eglGetCurrentContext()!=EGL_NO_CONTEXT &&
        (!HasGles31() || !eglGetProcAddress(function_name.c_str())))
        return true;
    if (const auto op=SamplerCoreOp(function_name);
        op && eglGetCurrentContext()!=EGL_NO_CONTEXT &&
        (!HasSamplerCore(*op) || !eglGetProcAddress(function_name.c_str())))
        return true;
    for(std::uint32_t op=0;const char* procedure=armr_egl_sync_name_v1(op);++op)
        if(function_name==procedure&&(!egl_fence_sync_available_||(op==4&&!egl_wait_sync_available_)))
            return true;
    if (eglGetCurrentContext()!=EGL_NO_CONTEXT) {
        for(std::uint32_t op=0;const char* procedure=armr_sync_name_v1(op);++op)
            if(function_name==procedure&&(!HasGlesCoreMinor('0')||!eglGetProcAddress(procedure)))
                return true;
    }
    if ((function_name=="glCompressedTexImage3D"||function_name=="glCompressedTexSubImage3D")&&
        eglGetCurrentContext()!=EGL_NO_CONTEXT&&
        (!HasGlesCoreMinor('0')||!eglGetProcAddress(function_name.c_str())))return true;
    if (eglGetCurrentContext()!=EGL_NO_CONTEXT) {
        for(std::uint32_t op=ARMR_TEXTURE_IIV;const char* procedure=armr_texture_name_v1(op);++op)
            if(function_name==procedure&&(!HasGlesCoreMinor('2')||!eglGetProcAddress(procedure)))
                return true;
    }
    if (const auto op=DrawBufferCoreOp(function_name);
        op && eglGetCurrentContext()!=EGL_NO_CONTEXT &&
        (!HasDrawBufferCore(*op) || !eglGetProcAddress(function_name.c_str())))
        return true;
    if(eglGetCurrentContext()!=EGL_NO_CONTEXT &&
        ((function_name=="glBufferStorage"||function_name=="glBufferStorageEXT")&&!HasBufferStorageExtension()))
        return true;
    if((function_name=="glCopyBufferSubData"||function_name=="glBindBufferBase"||function_name=="glBindBufferRange")&&
        eglGetCurrentContext()!=EGL_NO_CONTEXT && !HasGlesCoreMinor('0'))
        return true;
    const std::optional<std::uint64_t> address =
        registry->Resolve(function_name);
    if (address.has_value()) *result = *address;
    {
        static std::size_t logged_procs = 0;
        const bool log = !address.has_value() || logged_procs < 400;
        if (log) {
            if (address.has_value()) ++logged_procs;
            std::fprintf(stderr, "ISOMR_GETPROC %s -> %s\n",
                         function_name.c_str(),
                         address.has_value() ? "hit" : "MISS");
            std::fflush(stderr);
        }
    }
    return true;
}

bool NativeGles::CreateProgram(std::uint64_t* result,
                               std::string* error) {
    if (result == nullptr) {
        SetError(error, "native GLES glCreateProgram result is null");
        return false;
    }
    *result = 0;
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glCreateProgram requires the owned current native GPU context");
        return false;
    }
    std::lock_guard lock(shader_objects_mutex_);
    ClearGlErrors();
    const GLuint program = glCreateProgram();
    const auto e=glGetError();
    if (!program || e) {
        SetError(error,"host glCreateProgram failed with GL error "+std::to_string(e));
        return false;
    }
    if (!armr_shader_objects_register_v1(shader_objects_.get(),ARMR_PROGRAM_OBJECT,program)) {
        SetError(error,"host glCreateProgram returned a duplicate name");
        return false;
    }
    *result = program;
    return true;
}

bool NativeGles::AttachShader(std::uint32_t program,
                              std::uint32_t shader,
                              std::string* error) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glAttachShader requires the owned current native GPU context");
        return false;
    }
    std::lock_guard lock(shader_objects_mutex_);
    HarvestGuestGlErrors();
    if (!OwnsProgram(program) || !OwnsShader(shader)) {
        const auto known_program=OwnsProgram(program)||OwnsShader(program);
        const auto known_shader=OwnsShader(shader)||OwnsProgram(shader);
        LatchGuestGlError(known_program&&known_shader?GL_INVALID_OPERATION:GL_INVALID_VALUE);
        return true;
    }
    glAttachShader(program, shader);
    if (auto e=glGetError();e!=GL_NO_ERROR) LatchGuestGlError(e);
    return true;
}

bool NativeGles::BindAttribLocation(std::uint32_t program,
                                    std::uint32_t index,
                                    std::uint64_t name,
                                    std::string* error) {
    constexpr std::uint64_t kMaximumNameLength = 1024;
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glBindAttribLocation requires the owned current native GPU context");
        return false;
    }
    if (!OwnsProgram(program)) {
        SetError(error,
                 "native GLES glBindAttribLocation program is not owned");
        return false;
    }
    if (name == 0) {
        SetError(error,
                 "native GLES glBindAttribLocation guest name is invalid");
        return false;
    }
    std::uint64_t name_length = 0;
    if (!memory_->BoundedStringLength(name, kMaximumNameLength,
                                      &name_length, error))
        return false;
    if (name_length == kMaximumNameLength) {
        SetError(error,
                 "native GLES glBindAttribLocation guest name exceeds its bound");
        return false;
    }
    std::string attribute_name(static_cast<std::size_t>(name_length) + 1,
                               '\0');
    if (name_length != 0 &&
        !memory_->Read(name, attribute_name.data(),
                       static_cast<std::size_t>(name_length))) {
        SetError(error,
                 "native GLES glBindAttribLocation guest name is unreadable");
        return false;
    }
    ClearGlErrors();
    glBindAttribLocation(program, index, attribute_name.data());
    return CheckGlCall("glBindAttribLocation", error);
}

bool NativeGles::LinkProgram(std::uint32_t program, std::string* error) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glLinkProgram requires the owned current native GPU context");
        return false;
    }
    if (!OwnsProgram(program)) {
        SetError(error, "native GLES glLinkProgram program is not owned");
        return false;
    }
    ClearGlErrors();
    glLinkProgram(program);
    return CheckGlCall("glLinkProgram", error);
}

bool NativeGles::GetProgramInteger(std::uint32_t program,
                                   std::uint32_t name,
                                   std::uint64_t output,
                                   std::string* error) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,
                 "glGetProgramiv requires the owned current native GPU context");
        return false;
    }
    if (!OwnsProgram(program)) {
        SetError(error, "native GLES glGetProgramiv program is not owned");
        return false;
    }
    // Query pnames pass through to the host: an unknown enum is a recoverable
    // GL_INVALID_ENUM the guest can read back via glGetError (program-binary
    // probes like GL_PROGRAM_BINARY_LENGTH are optional ES3 queries), not a
    // contract failure worth aborting the session over.
    GLint value = 0;
    ClearGlErrors();
    glGetProgramiv(program, name, &value);
    const GLenum host_error = glGetError();
    if (host_error != GL_NO_ERROR) {
        LatchGuestGlError(static_cast<std::uint32_t>(host_error));
        value = 0;
    }
    const std::int32_t guest_value = value;
    if (output == 0 ||
        !memory_->Write(output, &guest_value, sizeof(guest_value))) {
        SetError(error, "native GLES glGetProgramiv guest output is invalid");
        return false;
    }
    return true;
}

bool NativeGles::GetVariableLocation(bool uniform,
                                     std::uint32_t program,
                                     std::uint64_t name,
                                     std::uint64_t* result,
                                     std::string* error) {
    constexpr std::uint64_t kMaximumNameLength = 1024;
    const char* call_name = uniform ? "glGetUniformLocation"
                                    : "glGetAttribLocation";
    if (result == nullptr) {
        SetError(error, std::string("native GLES ") + call_name +
                            " result is null");
        return false;
    }
    *result = 0;
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error, std::string(call_name) +
                            " requires the owned current native GPU context");
        return false;
    }
    if (!OwnsProgram(program)) {
        SetError(error, std::string("native GLES ") + call_name +
                            " program is not owned");
        return false;
    }
    if (name == 0) {
        SetError(error, std::string("native GLES ") + call_name +
                            " guest name is invalid");
        return false;
    }
    std::uint64_t name_length = 0;
    if (!memory_->BoundedStringLength(name, kMaximumNameLength,
                                      &name_length, error))
        return false;
    if (name_length == kMaximumNameLength) {
        SetError(error, std::string("native GLES ") + call_name +
                            " guest name exceeds its bound");
        return false;
    }
    std::string variable_name(static_cast<std::size_t>(name_length) + 1,
                              '\0');
    if (name_length != 0 &&
        !memory_->Read(name, variable_name.data(),
                       static_cast<std::size_t>(name_length))) {
        SetError(error, std::string("native GLES ") + call_name +
                            " guest name is unreadable");
        return false;
    }
    ClearGlErrors();
    const GLint location = uniform
                               ? glGetUniformLocation(program,
                                                      variable_name.data())
                               : glGetAttribLocation(program,
                                                     variable_name.data());
    if (!CheckGlCall(call_name, error)) return false;
    *result = static_cast<std::uint64_t>(
        static_cast<std::int64_t>(location));
    return true;
}

bool NativeGles::UseProgram(std::uint32_t program,std::string* error) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,"glUseProgram requires the owned current native GPU context");
        return false;
    }
    std::lock_guard lock(shader_objects_mutex_);
    if (program && !OwnsProgram(program)) {
        SetError(error,"native GLES glUseProgram program is not owned");
        return false;
    }
    const auto previous=CurrentProgram();
    ClearGlErrors();
    glUseProgram(program);
    if (!CheckGlCall("glUseProgram",error)) return false;
    if (previous != program && RetireShaderObjectLocked(ARMR_PROGRAM_OBJECT,previous))
        SweepShaderObjectsLocked(ARMR_SHADER_OBJECT);
    return true;
}
bool NativeGles::DeleteProgram(std::uint32_t program,std::string* error) {
    if (!initialized_ || shutdown_ || !is_current()) {
        SetError(error,"glDeleteProgram requires the owned current native GPU context");
        return false;
    }
    std::lock_guard lock(shader_objects_mutex_);
    if (!OwnsProgram(program)) {
        SetError(error,"native GLES glDeleteProgram program is not owned");
        return false;
    }
    if (armr_shader_objects_state_v1(shader_objects_.get(),ARMR_PROGRAM_OBJECT,program)==2) return true;
    ClearGlErrors();
    glDeleteProgram(program);
    if (!CheckGlCall("glDeleteProgram",error)) return false;
    armr_shader_objects_pending_v1(shader_objects_.get(),ARMR_PROGRAM_OBJECT,program);
    // A program can be current in *another* shared context. Keep it until
    // glIsProgram confirms the driver's actual deferred destruction.
    if (RetireShaderObjectLocked(ARMR_PROGRAM_OBJECT,program))
        SweepShaderObjectsLocked(ARMR_SHADER_OBJECT);
    return true;
}
bool NativeGles::DeletePrograms(std::string* error) {
    std::lock_guard lock(shader_objects_mutex_);
    if (CurrentProgram() && !UseProgram(0,error)) return false;
    SweepShaderObjectsLocked(ARMR_PROGRAM_OBJECT);
    for (const auto name:ShaderObjectNamesLocked(ARMR_PROGRAM_OBJECT,false)) {
        if (armr_shader_objects_state_v1(shader_objects_.get(),ARMR_PROGRAM_OBJECT,name)==2)
            continue; // real deletion already requested; do not repeat it
        ClearGlErrors();
        glDeleteProgram(name);
        if (!CheckGlCall("glDeleteProgram",error)) return false;
        armr_shader_objects_pending_v1(shader_objects_.get(),ARMR_PROGRAM_OBJECT,name);
    }
    SweepShaderObjectsLocked(ARMR_PROGRAM_OBJECT);
    SweepShaderObjectsLocked(ARMR_SHADER_OBJECT);
    // Remaining delete-requested objects are released by native context teardown.
    armr_shader_objects_forget_v1(shader_objects_.get(),ARMR_PROGRAM_OBJECT);
    return true;
}
bool NativeGles::DeleteShaders(std::string* error) {
    std::lock_guard lock(shader_objects_mutex_);
    SweepShaderObjectsLocked(ARMR_SHADER_OBJECT);
    for (const auto name:ShaderObjectNamesLocked(ARMR_SHADER_OBJECT,false)) {
        if (armr_shader_objects_state_v1(shader_objects_.get(),ARMR_SHADER_OBJECT,name)==2)
            continue;
        ClearGlErrors();
        glDeleteShader(name);
        if (!CheckGlCall("glDeleteShader",error)) return false;
        armr_shader_objects_pending_v1(shader_objects_.get(),ARMR_SHADER_OBJECT,name);
    }
    armr_shader_objects_forget_v1(shader_objects_.get(),ARMR_SHADER_OBJECT);
    return true;
}

bool NativeGles::DeleteGuestEglSyncs(std::string* error) {
    std::scoped_lock lock(guest_egl_mutex_);
    const auto* state=guest_egl_state_.get();
    while(const auto token=armr_egl_first_v2(state,ARMR_EGL_SYNC_OBJECT)) {
        const auto native=armr_egl_resolve_v2(state,ARMR_EGL_SYNC_OBJECT,token);
        std::uint64_t result=0;std::int32_t value=0;
        const auto status=IssueEglSyncDriver(this,1,reinterpret_cast<std::uintptr_t>(display_),
            native,0,0,&result,&value);
        if(status!=EGL_SUCCESS||!armr_egl_retire_v2(state,ARMR_EGL_SYNC_OBJECT,token)) {
            SetError(error,"native EGL fence retirement failed: "+std::to_string(status));
            return false;
        }
    }
    return true;
}

bool NativeGles::DeleteCurrentSyncObjects(std::string* error) {
    std::lock_guard lock(sync_mutex_);
    ClearGlErrors();
    const auto status=armr_sync_shutdown_v1(sync_objects_.get(),this,IssueSyncDriver);
    if(status!=GL_NO_ERROR) {
        SetError(error,"native GLES fence retirement failed: "+std::to_string(status));
        return false;
    }
    return true;
}

bool NativeGles::Shutdown(std::string* error) {
    if (shutdown_) {
        SetError(error, "native GLES is already shut down");
        return false;
    }
    if (owner_thread_id_ != 0 &&
        owner_thread_id_ != OwnerThreadId()) {
        SetError(error, "native GLES shutdown requires its owner thread");
        return false;
    }
    if (rendering_context_ != EGL_NO_CONTEXT && !is_current()) {
        SetError(error, "native GLES shutdown requires its current context");
        return false;
    }
#ifndef _WIN32
    if(worker_window_context_!=EGL_NO_CONTEXT) {
        std::lock_guard lock(worker_window_mutex_);
        if(worker_transfer_context_!=EGL_NO_CONTEXT){
            if(!eglDestroyContext(display_,worker_transfer_context_)){SetError(error,"worker transfer context teardown failed");return false;}
            worker_transfer_context_=EGL_NO_CONTEXT;worker_transfer_config_id_=0;worker_transfer_fbo_=0;
        }
        if(!eglDestroyContext(display_,worker_window_context_)){SetError(error,"worker window compositor teardown failed");return false;}
        worker_window_context_=EGL_NO_CONTEXT;
        std::fprintf(stderr,"ARMR_WORKER_WINDOW published=%zu displayed=%zu swaps=%zu\n",worker_published_,worker_displayed_,worker_window_swaps_);
    }
#endif
    if(cpu_context_!=EGL_NO_CONTEXT){
        if(!eglDestroyContext(display_,cpu_context_)){SetError(error,"CPU EGL context teardown failed");return false;}
        cpu_context_=EGL_NO_CONTEXT;
    }
    if(cpu_bits_&&!heap_->ReleasePinned(cpu_bits_,error))return false;
    cpu_bits_=0;
    for (std::uint64_t& address : string_guest_addresses_) {
        if (address == 0) continue;
        if (!heap_->Release(address, error)) return false;
        address = 0;
    }
    for(auto* address:{&guest_egl_version_string_,&guest_egl_vendor_string_,&guest_egl_apis_string_,&guest_egl_extensions_string_}) {
        if(*address&&!heap_->Release(*address,error))return false;
        *address=0;
    }
    if (!DeleteGuestEglSyncs(error) || !DeleteCurrentSyncObjects(error) || !DeleteCurrentPipelines(error) || !DeletePrograms(error) || !DeleteShaders(error)) return false;
    if (!DeleteCurrentRenderObjects(true,error) ||
        !DeleteCurrentRenderObjects(false,error)) return false;
    if (!DeleteCurrentTextures(error)) return false;
    if (rendering_context_ != EGL_NO_CONTEXT &&
        eglMakeCurrent(display_, EGL_NO_SURFACE, EGL_NO_SURFACE,
                       EGL_NO_CONTEXT) != EGL_TRUE) {
        SetError(error,
                 "native GLES could not clear its context during shutdown");
        return false;
    }
    if (!DestroyHostObjects(error)) return false;
    if (guest_native_window_ != 0) {
        if (!heap_->ReleasePinned(guest_native_window_, error)) return false;
        guest_native_window_ = 0;
    }

    // Native EGL share-group teardown retires actual driver references.
    { std::lock_guard lock(sampler_mutex_); armr_samplers_forget_v1(samplers_.get()); }
    {
        std::lock_guard map_lock(mapped_range_mutex_);
        ReleaseMappedBuffersLocked();
        armr_gl_buffers_forget_v1(guest_buffers_.get());
    }
    { std::lock_guard lock(vertex_context_mutex_); vertex_contexts_.clear(); }
    for (std::uint64_t& slot : vao_slots_) {
        if (slot != 0 && !heap_->Release(slot, error)) return false;
        slot = 0;
    }
    vao_slots_.clear();
    initialized_ = false;
    shutdown_ = true;
    return true;
}

#ifdef _WIN32
bool NativeGles::DestroyHostObjects(std::string* error) {
    const bool owns_host_objects =
        window_state_ != nullptr || window_ != nullptr ||
        device_context_ != nullptr || display_ != EGL_NO_DISPLAY ||
        surface_ != EGL_NO_SURFACE ||
        rendering_context_ != EGL_NO_CONTEXT;
    if (owns_host_objects &&
        (owner_thread_id_ == 0 ||
         owner_thread_id_ != OwnerThreadId())) {
        SetError(error,
                 "native GLES host teardown requires its owner thread");
        return false;
    }
    if (display_ != EGL_NO_DISPLAY &&
        eglGetCurrentContext() == rendering_context_) {
        if (eglMakeCurrent(display_, EGL_NO_SURFACE, EGL_NO_SURFACE,
                           EGL_NO_CONTEXT) != EGL_TRUE) {
            SetError(error,
                     "native GLES could not clear its context during host teardown");
            return false;
        }
    }
    if (display_ != EGL_NO_DISPLAY &&
        rendering_context_ != EGL_NO_CONTEXT) {
        if (eglDestroyContext(display_, rendering_context_) != EGL_TRUE) {
            SetError(error,
                     "native GLES could not destroy its ANGLE context");
            return false;
        }
        rendering_context_ = EGL_NO_CONTEXT;
    }
    if (display_ != EGL_NO_DISPLAY && surface_ != EGL_NO_SURFACE) {
        if (eglDestroySurface(display_, surface_) != EGL_TRUE) {
            SetError(error,
                     "native GLES could not destroy its ANGLE surface");
            return false;
        }
        surface_ = EGL_NO_SURFACE;
    }
    // Render-thread shared contexts/surfaces (Unity). These may still be bound
    // to the render thread; eglDestroy* flags them for deletion once unbound,
    // so tearing them down here is safe and best-effort.
    {
        std::scoped_lock lock(guest_egl_mutex_);
        // Destroy every remaining native guest object. Deferred ones have
        // already been submitted to EGL for destruction; never double-call.
        for(const std::uint32_t kind:{ARMR_EGL_CONTEXT_OBJECT,ARMR_EGL_SURFACE_OBJECT}){
            while(const auto token=armr_egl_first_v2(guest_egl_state_.get(),kind)){
                const auto raw=armr_egl_resolve_v2(guest_egl_state_.get(),kind,token);
                const bool ok=kind==ARMR_EGL_CONTEXT_OBJECT?
                    eglDestroyContext(display_,reinterpret_cast<EGLContext>(raw)):
                    eglDestroySurface(display_,reinterpret_cast<EGLSurface>(raw));
                if(!ok)(void)eglGetError(); // Native display termination owns final retirement.
                (void)armr_egl_retire_v2(guest_egl_state_.get(),kind,token);
            }
        }
    }
    surface_width_ = 0;
    surface_height_ = 0;
    if (display_ != EGL_NO_DISPLAY) {
        if (eglTerminate(display_) != EGL_TRUE) {
            SetError(error,
                     "native GLES could not terminate its ANGLE display");
            return false;
        }
        display_ = EGL_NO_DISPLAY;
    }
    armr_egl_reset_v2(guest_egl_state_.get());
    if (device_context_ != nullptr && window_ != nullptr) {
        if (ReleaseDC(window_, device_context_) == 0) {
            SetError(error,
                     "native GLES could not release its Win32 device context");
            return false;
        }
        device_context_ = nullptr;
    } else if (device_context_ != nullptr) {
        SetError(error,
                 "native GLES device context has no owning Win32 window");
        return false;
    }
    // In hosted mode the fixed render-target host is a separate window from
    // the display child; destroy it explicitly (it is also a child of window_
    // and would be destroyed with it, but the explicit order is clearer and
    // keeps the EGL surface destroyed before either HWND goes away).
    if (surface_window_ != nullptr && surface_window_ != window_) {
        if (IsWindow(surface_window_))
            (void)DestroyWindow(surface_window_);
        surface_window_ = nullptr;
    }
    if (window_ != nullptr) {
        if (!DestroyWindow(window_)) {
            SetError(error,
                     "native GLES could not destroy its Win32 window");
            return false;
        }
        window_ = nullptr;
    }
    surface_window_ = nullptr;
    window_state_.reset();
    hardware_accelerated_ = false;
    owner_thread_id_ = 0;
    return true;
}
#else
#include "native_gles_posix.inc"
#endif

}  // namespace isomr
