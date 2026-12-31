#pragma once

#include <EGL/egl.h>

#include <array>
#include <atomic>
#include <chrono>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <mutex>
#include <optional>
#include <string>
#include <string_view>
#include <unordered_map>
#include <unordered_set>
#include <vector>

struct ArmrPresentPacer;
struct ArmrVertexTable;
struct ArmrMappedBuffers;
struct ArmrTextureLevels;
struct ArmrTextures;
struct ArmrRenderNames;
struct ArmrShaderObjects;
struct ArmrGlErrors;
struct ArmrSamplers;
struct ArmrSyncs;
struct HDC__;
struct HWND__;

struct ArmrGlBuffers;
struct ArmrEglState;
namespace isomr {

class Aarch64ImportRegistry;
class GuestAddressSpace;
class GuestHeap;
struct NativeWindowState;

enum class NativePointerAction : std::uint8_t {
    kDown = 0,
    kUp = 1,
    kMove = 2,
    kCancel = 3,
};

// Earlier physical samples of this MOVE, oldest first. Legacy Lua consumers
// still receive a single coalesced position; NativeActivity can retain the path.
struct NativeMotionSample {
    std::int32_t x, y, client_width, client_height;
    std::uint64_t enqueued_ns;
};
struct NativePointerEvent {
    NativePointerAction action = NativePointerAction::kCancel;
    std::int32_t x = 0;
    std::int32_t y = 0;
    std::int32_t client_width = 0;
    std::int32_t client_height = 0;
    // Address-free monotonic timestamp captured when the owner thread accepts
    // the Win32 message. Guest delivery remains queued and non-reentrant.
    std::uint64_t enqueued_ns = 0;
    std::vector<NativeMotionSample> history{};
    // NativeActivity only. Host device/contact IDs never enter a guest register.
    bool touch_contact = false;
    bool cancel_if_active = false;
    std::int64_t device = 0, finger = 0;
    float normalized_x = 0, normalized_y = 0, pressure = 0;
};

enum class NativeKeyAction : std::uint8_t {
    // WM_CHAR committed text (UTF-16 code unit). Delivers a character.
    kChar = 0,
    // WM_KEYDOWN / WM_KEYUP virtual-key transitions (deliver a keycode).
    kKeyDown = 1,
    kKeyUp = 2,
};

struct NativeKeyEvent {
    NativeKeyAction action = NativeKeyAction::kChar;
    // UTF-16 code unit for kChar; Win32 virtual-key code for key transitions.
    std::uint32_t code = 0;
    std::uint64_t enqueued_ns = 0;
};

// Opt-in actual owner-window observations, not guest callback invocations.
enum class NativeWindowStateAction : std::uint8_t {
    kFocusLost = 0, kFocusGained = 1, kMinimized = 2, kRestored = 3
};
struct NativeWindowStateEvent {
    NativeWindowStateAction action;
    std::uint64_t enqueued_ns;
};

class NativeGles {
public:
    NativeGles(GuestHeap* heap, GuestAddressSpace* memory);
    ~NativeGles();

    NativeGles(const NativeGles&) = delete;
    NativeGles& operator=(const NativeGles&) = delete;

    bool Initialize(std::string* error);
    bool RegisterImports(Aarch64ImportRegistry* registry,
                         std::string* error);
    bool RegisterDeferredGlesImports(Aarch64ImportRegistry* registry,
                                     std::string* error);
    // Registers the guest-visible EGL + ANativeWindow surface lifecycle.
    // Unity's GfxDevice runs on a dedicated render thread and drives EGL
    // itself (eglCreateContext/eglCreateWindowSurface/eglMakeCurrent/
    // eglSwapBuffers), so each non-owner thread gets a shared host context and
    // its own surface; Present() then composites that surface to the window.
    bool EnableGuestOwnerEgl(std::string* error);
    bool RestoreHostOwnerEgl(std::string* error);
    bool RegisterGuestSurfaceImports(Aarch64ImportRegistry* registry,
                                     std::string* error);
    bool MakeCurrent(std::string* error);
    bool ClearCurrent(std::string* error);
    bool Show(std::string* error);
#ifndef _WIN32
    // Present a game-authored message, not an OS permission prompt. Success
    // requires an actual response from a human-visible SDL desktop window.
    bool ShowGameDialog(const std::string& title, const std::string& message,
                        const std::string& button, bool cancelable,
                        bool* accepted, std::string* error);
#endif
    // Requests the normal owner-window WM_CLOSE path. This is used by
    // bounded local lifecycle tests; production close still originates from
    // the user's Win32 window action.
    bool RequestClose(std::string* error);
    // Dispatches owner-thread Win32 messages without exposing or consuming
    // the pointer-event queue used by guest delivery.
    bool PumpOwnerMessages(std::string* error);
    bool PumpEvents(bool* close_requested,
                    std::vector<NativePointerEvent>* pointer_events,
                    std::string* error);
    bool AcknowledgePointerEvent(const NativePointerEvent& event,
                                 std::string* error);
    // Drains the queued text/key events the window procedure captured during
    // the most recent owner-thread pump. Unlike pointer events these are
    // fire-and-forget: delivery failure aborts the pump loop, so the queue is
    // consumed wholesale here. Owner thread only, non-reentrant.
    bool DrainKeyEvents(std::vector<NativeKeyEvent>* key_events,
                        std::string* error);
    // Only the NativeActivity owner opts into this bounded ordered feed.
    // Existing Lua profiles do not accumulate unused lifecycle events.
    // 0 inactive, 1 actual foreground window, 2 explicitly offscreen (virtual inputs only).
    int ControllerFocusMode() const;
    std::uint64_t NextControllerSampleTime();
    bool EnableWindowStateEvents(std::string* error);
#ifndef _WIN32
    bool EnableWorkerWindow(std::string* error);
    bool DrainWorkerWindow(std::string* error);
#endif
    bool DrainWindowStateEvents(std::vector<NativeWindowStateEvent>* events,
                                std::string* error);
    bool DrainCpuWindow(bool* active,std::string* error);
    bool Present(std::string_view source, std::string* error);
    bool Shutdown(std::string* error);

    // Process-wide present pacing: after each successful swap, wait until
    // 1/fps since the previous present. Zero disables pacing (default). The
    // executable's fast guest paths let the guest engine outrun real time,
    // and Candy's engine ties game speed to frames, so a 60 fps cap restores
    // normal speed. One NativeGles instance exists per process.
    static void SetProcessPresentPacingFps(double fps) {
        process_present_pacing_fps_.store(
            fps, std::memory_order_relaxed);
    }

    // Process-wide initial host window client size. Zero keeps the built-in
    // 1280x720 default. The guest receives the same size through the bridge
    // initialize/screen-size stages, and pointer events are already scaled to
    // the live client rectangle, so any orientation works.
    static void SetProcessInitialSurfaceSize(std::int32_t width,
                                             std::int32_t height) {
        process_initial_surface_width_.store(
            width, std::memory_order_relaxed);
        process_initial_surface_height_.store(
            height, std::memory_order_relaxed);
    }

    // Process-wide host shell window for the ARMR game window. When set,
    // Initialize creates the input/present surface as a child of this shell
    // instead of a standalone top-level window, and creates a separate
    // fixed-size surface window for the EGL render target so the guest
    // logical size stays fixed while the host scales the presented image.
    // Must be called before Initialize on the owning thread.
    static void SetProcessHostWindow(HWND__* host_window) {
        process_host_window_.store(host_window, std::memory_order_relaxed);
    }

    // The fixed guest logical surface size Initialize will use (the process
    // initial surface size, defaulting to 1280x720). The host shell reads
    // this to size its aspect-fit viewport before the surface exists.
    static void ProcessLogicalSurfaceSize(std::int32_t* width,
                                          std::int32_t* height) {
        const std::int32_t w =
            process_initial_surface_width_.load(std::memory_order_relaxed);
        const std::int32_t h =
            process_initial_surface_height_.load(std::memory_order_relaxed);
        if (width != nullptr) *width = w > 0 ? w : 1280;
        if (height != nullptr) *height = h > 0 ? h : 720;
    }

    bool initialized() const { return initialized_; }
    bool is_current() const;
    bool hardware_accelerated() const { return hardware_accelerated_; }
    std::size_t guest_string_count() const {
        std::size_t count = 0;
        for (const std::uint64_t address : string_guest_addresses_)
            if (address != 0) ++count;
        return count;
    }
    std::size_t texture_count() const;
    std::size_t renderbuffer_count() const;
    std::size_t framebuffer_count() const;
    std::size_t shader_count() const;
    std::size_t program_count() const;
    std::size_t vertex_attribute_pointer_count() const;
    std::size_t draw_call_count() const { return draw_call_count_; }
    std::size_t draw_readback_count() const { return draw_readback_count_; }
    std::size_t inactive_enabled_attribute_skip_count() const {
        return inactive_enabled_attribute_skip_count_;
    }
    std::uint32_t bound_framebuffer() const;
    std::size_t last_sampled_pixel_count() const {
        return last_sampled_pixel_count_;
    }
    std::size_t last_lit_pixel_count() const {
        return last_lit_pixel_count_;
    }
    std::size_t last_nonzero_alpha_pixel_count() const {
        return last_nonzero_alpha_pixel_count_;
    }
    std::uint32_t last_max_rgb() const { return last_max_rgb_; }
    bool lit_pixel_observed() const { return lit_pixel_observed_; }
    bool window_visible() const;
    HWND__* window_handle() const { return window_; }
    // True once the hosted shell delivered a cooperative close to the guest
    // surface. Only meaningful in hosted mode — a standalone window keeps its
    // own close flag and is not reported here so headless/legacy keep-alives
    // are unchanged.
    bool window_close_requested() const;
    std::size_t pending_pointer_event_count() const;
    // Owner-thread configuration, before the launch loop starts.
    void SetPeriodicPixelDiagnostics(bool enabled) { periodic_pixel_diagnostics_.store(enabled, std::memory_order_relaxed); }
    std::size_t present_count() const { return present_count_; }
    std::size_t lit_present_count() const { return lit_present_count_; }
    // Successful full-frame transfers (including GDI presentation), not
    // samples. A diagnostic on a GDI frame must not require two transfers.
    std::size_t present_transfer_count() const { return present_transfer_count_; }
    std::size_t present_readback_count() const {
        return present_readback_count_;
    }

private:
    static std::atomic<double> process_present_pacing_fps_;
    static std::atomic<std::int32_t> process_initial_surface_width_;
    static std::atomic<std::int32_t> process_initial_surface_height_;
    static std::atomic<HWND__*> process_host_window_;
    void PaceAfterSwap();

    bool GetString(std::uint32_t name, std::uint64_t* result,
                   std::string* error);
    bool GetStringIndexed(std::uint32_t name, std::uint32_t index,
                          std::uint64_t* result, std::string* error);
    bool DeleteCurrentTextures(std::string* error);
    bool ActiveTexture(std::uint32_t texture, std::string* error);
    // Bound texture name on the active unit for an upload target: either
    // GL_TEXTURE_2D or a cube-face target (POSITIVE_X..NEGATIVE_Z). Returns 0
    // when the target is not an upload target or nothing is bound.
    std::uint32_t BoundTextureForUploadTarget(std::uint32_t target) const;
    bool GenerateRenderbuffers(std::uint64_t count, std::uint64_t output,
                               std::string* error);
    bool BindRenderbuffer(std::uint32_t target, std::uint32_t renderbuffer,
                          std::string* error);
    bool RenderbufferStorage(std::uint32_t target,
                             std::uint32_t internal_format,
                             std::int32_t width, std::int32_t height,
                             std::string* error);
    bool DeleteRenderbuffers(std::uint64_t count, std::uint64_t input,
                             std::string* error);
    bool GenerateFramebuffers(std::uint64_t count, std::uint64_t output,
                              std::string* error);
    bool BindFramebuffer(std::uint32_t target, std::uint32_t framebuffer,
                         std::string* error);
    bool FramebufferTexture2d(std::uint32_t target,
                              std::uint32_t attachment,
                              std::uint32_t texture_target,
                              std::uint32_t texture, std::int32_t level,
                              std::string* error);
    bool FramebufferRenderbuffer(std::uint32_t target,
                                 std::uint32_t attachment,
                                 std::uint32_t renderbuffer_target,
                                 std::uint32_t renderbuffer,
                                 std::string* error);
    bool CheckFramebufferStatus(std::uint32_t target, std::uint64_t* result,
                                std::string* error);
    bool DeleteFramebuffers(std::uint64_t count, std::uint64_t input,
                            std::string* error);
    bool SetCapability(std::uint32_t capability, bool enabled,
                       std::string* error);
    bool SetVertexAttributeArray(std::uint32_t index, bool enabled,
                                 std::string* error);
    bool VertexAttributePointer(std::uint32_t index, std::int32_t size,
                                std::uint32_t type, bool normalized,
                                std::int32_t stride, std::uint64_t pointer,
                                std::string* error, bool integer_attrib = false);
    bool VertexAttribute2fv(std::uint32_t index, std::uint64_t values,
                            std::string* error);
    bool VertexAttribute3fv(std::uint32_t index, std::uint64_t values,
                            std::string* error);
    bool VertexAttribute4fv(std::uint32_t index, std::uint64_t values,
                            std::string* error);
    bool DrawElements(std::uint32_t mode, std::int32_t count,
                      std::uint32_t type, std::uint64_t indices,
                      std::string* error);
    bool PixelStore(std::uint32_t name, std::int32_t value,
                    std::string* error);
    bool TexImage2d(std::uint32_t target, std::int32_t level,
                    std::int32_t internal_format, std::int32_t width,
                    std::int32_t height, std::int32_t border,
                    std::uint32_t format, std::uint32_t type,
                    std::uint64_t stack_pointer, std::string* error);
    bool TexSubImage2d(std::uint32_t target, std::int32_t level,
                       std::int32_t x_offset, std::int32_t y_offset,
                       std::int32_t width, std::int32_t height,
                       std::uint32_t format, std::uint32_t type,
                       std::uint64_t stack_pointer, std::string* error);
    bool CreateShader(std::uint32_t type, std::uint64_t* result,
                      std::string* error);
    bool ShaderSource(std::uint32_t shader, std::int32_t count,
                      std::uint64_t strings, std::uint64_t lengths,
                      std::string* error);
    bool CompileShader(std::uint32_t shader, std::string* error);
    bool GetShaderInteger(std::uint32_t shader, std::uint32_t name,
                          std::uint64_t output, std::string* error);
    enum class ShaderText { Source, CompilerLog, LinkerLog };
    bool GetShaderText(ShaderText kind, std::uint32_t object, std::int32_t size,
                       std::uint64_t length_out, std::uint64_t text_out, std::string* error);
    bool DeleteShader(std::uint32_t shader, std::string* error);
    bool GetProcAddress(const Aarch64ImportRegistry* registry,
                        std::uint64_t name, std::uint64_t* result,
                        std::string* error);
    bool CreateProgram(std::uint64_t* result, std::string* error);
    bool AttachShader(std::uint32_t program, std::uint32_t shader,
                      std::string* error);
    bool BindAttribLocation(std::uint32_t program, std::uint32_t index,
                            std::uint64_t name, std::string* error);
    bool LinkProgram(std::uint32_t program, std::string* error);
    bool GetProgramInteger(std::uint32_t program, std::uint32_t name,
                           std::uint64_t output, std::string* error);

    bool GetVariableLocation(bool uniform, std::uint32_t program,
                             std::uint64_t name, std::uint64_t* result,
                             std::string* error);
    bool UseProgram(std::uint32_t program, std::string* error);
    bool DeleteProgram(std::uint32_t program, std::string* error);
    bool DeletePrograms(std::string* error);
    bool DeleteShaders(std::string* error);
    bool InitializeEglNamespace(std::string* error);
    bool DestroyHostObjects(std::string* error);
    void DestroyHostObjects() {
        (void)DestroyHostObjects(nullptr);
    }

    GuestHeap* heap_ = nullptr;
    GuestAddressSpace* memory_ = nullptr;
    std::unique_ptr<ArmrPresentPacer,void(*)(ArmrPresentPacer*)> present_pacer_;
    std::atomic<bool> pacing_was_active_{false};
    std::unique_ptr<NativeWindowState> window_state_;
    // Windows: the Win32 window. Linux: the SDL_Window, stored as this
    // opaque pointer type so the members and checks stay shared.
    HWND__* window_ = nullptr;
    // Hosted mode: the EGL render target lives on this separate fixed-size
    // window so the guest logical size stays constant while the display
    // child (window_) is resized/scaled by the host shell. Equals window_
    // in standalone mode.
    HWND__* surface_window_ = nullptr;
    HDC__* device_context_ = nullptr;
    EGLDisplay display_ = EGL_NO_DISPLAY;
    EGLSurface surface_ = EGL_NO_SURFACE;
    EGLContext rendering_context_ = EGL_NO_CONTEXT;
    std::int32_t surface_width_ = 0;
    std::int32_t surface_height_ = 0;
    // Distinct guest-visible GL errors keyed by the actual EGL context.
    // Host diagnostic errors are not inserted into this bounded Rust table.
    std::mutex guest_gl_errors_mutex_;
    std::unique_ptr<ArmrGlErrors,void(*)(ArmrGlErrors*)> guest_gl_errors_;
    void LatchGuestGlError(std::uint32_t error);
    void HarvestGuestGlErrors();
    std::uint32_t TakeGuestGlError();
    void ForgetGuestGlErrors(EGLContext context);
    std::array<std::uint64_t, 5> string_guest_addresses_{};
    // Guest-copied per-extension strings for glGetStringi, keyed by index.
    std::unordered_map<std::uint32_t, std::uint64_t>
        indexed_string_guest_addresses_;
    // Guest textures share object names between contexts, while bindings are
    // read from the actual current context. Rust owns exact face/level
    // definition history used by conservative compatibility retries.
    mutable std::mutex texture_mutex_;
    std::unique_ptr<ArmrTextures, void(*)(ArmrTextures*)> texture_objects_;
    std::unique_ptr<ArmrTextureLevels, void(*)(ArmrTextureLevels*)> texture_levels_;
    bool CanDefineMissingTextureLevel(std::uint32_t texture,std::uint32_t target,
                                      std::int32_t level);
    std::vector<std::uint64_t> vao_slots_;
    std::uint32_t screen_fbo_ = 0;
    EGLContext screen_fbo_context_ = EGL_NO_CONTEXT;
    bool screen_fbo_attached_ = false;
    // Rust owns all guest allocation leases keyed by the shared GL object,
    // for both the legacy OES and core ES3 mapping APIs. This lock also spans
    // native map/copy/flush calls to prevent simultaneous lease transitions.
    std::mutex mapped_range_mutex_;
    std::unique_ptr<ArmrMappedBuffers, void(*)(ArmrMappedBuffers*)> mapped_range_buffers_;
    std::unique_ptr<ArmrGlBuffers, void(*)(ArmrGlBuffers*)> guest_buffers_;
    std::unique_ptr<ArmrEglState, void(*)(ArmrEglState*)> guest_egl_state_;
    void ForgetMappedBufferLocked(std::uint32_t buffer);
    void ReleaseMappedBuffersLocked();
    // Rust virtual guest fence identities under the shared context lock.
    std::mutex sync_mutex_;
    std::unique_ptr<ArmrSyncs,void(*)(ArmrSyncs*)> sync_objects_;
    bool DeleteCurrentSyncObjects(std::string* error);
    // Rust owns guest names across the shared contexts. Lock across each
    // native dispatch; binding and deferred object references are GL state.
    std::mutex sampler_mutex_;
    std::unique_ptr<ArmrSamplers,void(*)(ArmrSamplers*)> samplers_;
    std::vector<std::string> vao_trampoline_names_;
    std::vector<std::string> vao_trampoline_targets_;

public:
    // After the import registry seals, point the cocos2d OESEXT
    // function-pointer slots at the callable trampolines.
    bool ResolveVaoTrampolines(const Aarch64ImportRegistry* registry,
                               std::string* error);
    // Restore the viewport to the surface size when a context rebinding
    // reset it to degenerate dimensions (ANGLE resets on make-current).
    void EnsureDrawableViewport();
    // Screen render target for the EAMT device: the guest stub
    // GetGLViewSysFBO returns -1, which disables the EAMT offscreen
    // pipeline; the probe serves this FBO instead. The color attachment
    // (the screen image texture) is attached lazily when its upload is
    // observed.
    std::uint32_t EnsureScreenFbo();
    std::uint32_t screen_fbo() const { return screen_fbo_; }
    // Bind the screen FBO so a guest-side batch flush renders into the
    // screen image texture (tex15) instead of the window.
    bool BindScreenTarget(std::string* error);
    // Bind framebuffer 0 (the window) — restores the composite target.
    bool BindWindowTarget(std::string* error);
    // Stage every enabled, program-active client-memory vertex attribute
    // into host-side storage and repoint the host attributes at it.
    // `maximum_vertex` is the largest vertex index the draw will read;
    // `initial_staging` reserves staging budget already consumed by the
    // caller (index bytes for glDrawElements). Attribute states recorded as
    // buffer offsets are left untouched — the host attribute already
    // references the correct buffer. Shared by the glDrawElements and
    // glDrawArrays client-array paths.
    class InactiveAttributeScope {
    public:
        InactiveAttributeScope() = default;
        ~InactiveAttributeScope();
        InactiveAttributeScope(const InactiveAttributeScope&) = delete;
        InactiveAttributeScope& operator=(const InactiveAttributeScope&) = delete;
        bool Disable(std::uint32_t attribute, std::string* error);
        void Restore();
    private:
        std::vector<std::uint32_t> masked_;
        bool restored_ = false;
    };
    bool StageClientVertexAttributes(std::uint32_t program,std::uint32_t maximum_vertex,
                                     std::size_t initial_staging,
                                     std::string* error,
                                     std::uint32_t instances = 1,
                                     InactiveAttributeScope* inactive_scope = nullptr);
    bool HasEnabledClientVertices();
    bool StageIndexedClientVertices(std::uint32_t program,std::uint32_t type, const std::uint8_t* indices,
                                    std::size_t index_bytes, std::int32_t base,
                                    std::uint32_t instances, std::uint32_t* maximum_vertex,
                                    std::string* error,
                                    InactiveAttributeScope* inactive_scope = nullptr);
    bool StageBoundElementClients(std::uint32_t program,std::uint32_t type, std::uint64_t offset,
                                  std::size_t index_bytes, std::int32_t base,
                                  std::uint32_t instances, std::string* error,
                                  InactiveAttributeScope* inactive_scope = nullptr);
    // Consume a host GL error after a draw call: log it with context, latch
    // it into the current context's guest error flags so glGetError observes it,
    // and let the call succeed. A host GL error is guest-visible state (the
    // call no-ops on real GLES), not a shim failure — returning false here
    // would kill the guest thread over a recoverable driver condition.
    void LatchDrawGlError(const char* name);
    // Latch a guest-visible GL error into the current context (as
    // glGetError reports it) without failing the dispatch. ES3 handlers
    // use these for validation failures real GLES surfaces through
    // glGetError rather than a process abort.
    void LatchInvalidOperationError();
    void LatchInvalidValueError();
    // ES3 indexed-draw variants (instanced / base-vertex / ranged). Shared
    // client-index staging and per-context program sync. A present instance count
    // selects the instanced host call; has_base_vertex selects the
    // base-vertex variant; ranged selects the glDrawRangeElements form.
    bool DrawIndexedEs3(std::uint32_t mode, std::int32_t count,
                        std::uint32_t type, std::uint64_t indices,
                        std::optional<std::int32_t> instance_count,
                        bool has_base_vertex, std::int32_t base_vertex,
                        bool ranged, std::uint32_t range_start,
                        std::uint32_t range_end, const char* name,
                        std::string* error);
    // Construct the EAMTGL20StateManager host-side at first use (the guest
    // constructor never runs on this route) and publish it into the device.
    void EnsureStateManagerConstructed();

private:
    // Names are kept in Rust: context-local framebuffer containers and
    // share-group renderbuffers. Native GL remains the binding authority.
    mutable std::mutex render_names_mutex_;
    std::unique_ptr<ArmrRenderNames,void(*)(ArmrRenderNames*)> render_names_;
    bool GenerateRenderObjects(bool framebuffer,std::uint64_t count,std::uint64_t output,std::string* error);
    bool DeleteRenderObjects(bool framebuffer,std::uint64_t count,std::uint64_t input,std::string* error);
    bool DeleteCurrentRenderObjects(bool framebuffer,std::string* error);
    void ForgetFramebufferContext(EGLContext context);
    bool ReadRenderBinding(std::uint32_t pname,std::uint32_t* output,std::string* error);

    // Rust tracks shared object names with deletion-requested state. The
    // driver alone knows whether other contexts/programs keep an object live.
    mutable std::recursive_mutex shader_objects_mutex_;
    std::unique_ptr<ArmrShaderObjects,void(*)(ArmrShaderObjects*)> shader_objects_;
    bool OwnsShaderObject(std::uint32_t kind,std::uint32_t name) const;
    bool OwnsShader(std::uint32_t name) const;
    bool OwnsProgram(std::uint32_t name) const;
    bool RetireShaderObjectLocked(std::uint32_t kind,std::uint32_t name) const;
    void SweepShaderObjectsLocked(std::uint32_t kind) const;
    std::vector<std::uint32_t> ShaderObjectNamesLocked(std::uint32_t kind,bool pending) const;
    std::uint32_t CurrentProgram() const;
    std::uint32_t CurrentVertexProgram() const;
    mutable std::mutex pipeline_mutex_;
    std::unique_ptr<ArmrRenderNames,void(*)(ArmrRenderNames*)> pipeline_names_;
    bool DeleteCurrentPipelines(std::string* error);
    struct VertexContext {
        VertexContext();
        ~VertexContext();
        VertexContext(const VertexContext&) = delete;
        VertexContext& operator=(const VertexContext&) = delete;
        ArmrVertexTable* table;
        struct MsaaWindow {unsigned fbo=0;std::size_t cost=0;};
        std::unordered_map<std::uint64_t,MsaaWindow> msaa_windows;
        std::uint32_t vao = 0;
        bool used_divisor = false;
        bool destroy_requested = false; // protected by vertex_context_mutex_
        std::unordered_set<std::uint32_t> vao_names;
        using Staging = std::unordered_map<std::uint32_t, std::vector<std::uint8_t>>;
        std::unordered_map<std::uint32_t, Staging> staging_by_vao;
    };
    // EGL permits only a single thread to own a current context. The map
    // itself is shared across render threads and therefore locked.
    std::shared_ptr<VertexContext> CurrentVertexContext();
    void ReleaseVertexContext(EGLContext old_context);
    mutable std::mutex vertex_context_mutex_;
    std::unordered_map<EGLContext,std::shared_ptr<VertexContext>> vertex_contexts_;
    std::size_t draw_call_count_ = 0;
    std::size_t draw_readback_count_ = 0;
    std::size_t present_count_ = 0;
    std::size_t lit_present_count_ = 0;
    std::size_t present_readback_count_ = 0;
    std::size_t present_transfer_count_ = 0;
    std::size_t last_present_draw_count_ = 0;
    std::size_t inactive_enabled_attribute_skip_count_ = 0;
    bool inactive_enabled_attribute_reported_ = false;
    bool draw_capture_written_ = false;
    std::size_t last_sampled_pixel_count_ = 0;
    std::size_t last_lit_pixel_count_ = 0;
    std::size_t last_nonzero_alpha_pixel_count_ = 0;
    std::uint32_t last_max_rgb_ = 0;
    std::uint32_t owner_thread_id_ = 0;
    // Guest EGL surface handoff (Unity render thread). config_ is the host
    // window config chosen at init, kept so guest eglCreateContext /
    // eglCreateWindowSurface / eglCreatePbufferSurface can mint shared host
    // objects on whichever guest thread drives the EGL lifecycle.
    // Native EGL objects remain private. Rust maps all guest EGL handles
    // and current binding lifetime; ANativeWindow itself is a guest address.
    EGLConfig config_ = nullptr;
    EGLint guest_egl_major_=1, guest_egl_minor_=4;
    bool egl_fence_sync_available_=false,egl_wait_sync_available_=false;
    bool DeleteGuestEglSyncs(std::string* error);
    std::uint64_t guest_native_window_ = 0;
    // Guest worker produces complete CPU buffers; only window owner may swap.
    struct CpuImage { std::vector<std::uint8_t> pixels; int w=0,h=0,format=1; };
    std::mutex cpu_window_lock_;
    int cpu_w_=0,cpu_h_=0,cpu_format_=1;
    std::uint64_t cpu_bits_=0; std::size_t cpu_bytes_=0;
    unsigned long cpu_lock_owner_=0;
    bool cpu_started_=false;
    CpuImage cpu_pending_;
    std::vector<std::uint8_t> cpu_spare_;
    int cpu_texture_w_=0,cpu_texture_h_=0,cpu_texture_format_=0;
    EGLContext cpu_context_=EGL_NO_CONTEXT;
    unsigned int cpu_program_=0,cpu_texture_=0,cpu_vertices_=0;
    std::size_t cpu_swaps_=0;
    bool ShowCpuImage(const CpuImage&,std::string*);
#ifndef _WIN32
    // Owned exclusively by the private compositor (never shared with guest GL).
    std::mutex worker_window_mutex_;
    EGLContext worker_window_context_=EGL_NO_CONTEXT;
    EGLContext worker_transfer_context_=EGL_NO_CONTEXT;
    EGLint worker_transfer_config_id_=0,worker_root_config_id_=0;
    std::uint32_t worker_transfer_fbo_=0,worker_root_transfer_fbo_=0;
    unsigned int worker_window_program_=0,worker_window_tex_=0,worker_window_vertices_=0;
    int worker_texture_w_=0,worker_texture_h_=0;
    std::size_t worker_published_=0,worker_displayed_=0,worker_window_swaps_=0,worker_capture_index_=1;
    bool worker_root_capture_done_=false;
    bool SetWorkerDrawable(std::uint64_t,bool,std::string*);
    bool PublishWorkerWindow(EGLSurface,EGLint,EGLint,std::string*);
#endif
    mutable std::mutex guest_egl_mutex_;
    std::uint64_t guest_egl_version_string_ = 0;
    std::uint64_t guest_egl_vendor_string_ = 0;
    std::uint64_t guest_egl_apis_string_ = 0;
    std::uint64_t guest_egl_extensions_string_ = 0;
    bool guest_owner_egl_ = false;
    bool initialized_ = false;
    bool hardware_accelerated_ = false;
    std::atomic<bool> lit_pixel_observed_{false};
    std::atomic<bool> periodic_pixel_diagnostics_{false};
    // When true, Present blits the read-back default framebuffer to the Win32
    // window via GDI in addition to eglSwapBuffers. This is a workaround for
    // ANGLE window surfaces whose D3D11 present does not composite onto the
    // visible HWND (genuine guest fb0 reaches the window regardless).
    bool gdi_present_ = false;
    // Reused present readback scratch so the per-frame GDI present does not
    // allocate a full-frame buffer every present. present_pixels_ holds the
    // raw glReadPixels result; present_bgra_ holds the swizzled copy when the
    // direct GL_BGRA read is unavailable.
    std::vector<std::uint8_t> present_pixels_;
    std::vector<std::uint8_t> present_bgra_;
    // Present cost telemetry (ISOMR_PRESENT_COST, every 120 presents): time
    // spent in the GDI readback+blit fallback versus the whole frame interval.
    std::mutex present_timing_mutex_;
    std::size_t timing_framebuffer_queries_ = 0;
    std::chrono::steady_clock::time_point last_present_cost_tick_{};
    bool have_present_cost_tick_ = false;
    bool saw_startup_surface_swap_ = false;
    std::array<std::uint64_t, 120> present_intervals_ns_{};
    std::size_t present_interval_count_ = 0;
    std::chrono::nanoseconds present_cost_gdi_{};
    std::size_t present_cost_frames_ = 0;
    // Set false once a GL_BGRA readback reports an error so the present path
    // stops retrying it and falls back to RGBA + host swizzle.
    bool bgra_read_supported_ = true;
    bool shutdown_ = false;
    // True when window_ is a child of an external host shell (the ARMR game
    // window) and surface_window_ carries the fixed-size EGL render target.
    bool hosted_ = false;
#ifndef _WIN32
    // Linux: the host_window::NativeWindow (SDL window and the native
    // handles EGL renders into) that window_ belongs to; owned.
    void* native_window_ = nullptr;
#endif
};

}  // namespace isomr
