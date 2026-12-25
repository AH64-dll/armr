// POSIX (Linux) versions of the NativeGles members that own the window.
// Included at the end of native_gles.cpp inside namespace isomr. The guest
// renders with the system EGL/GLES (Mesa or the GPU vendor's driver) into an
// SDL2 window; eglSwapBuffers shows the frame, so the GDI readback the
// Windows/ANGLE path needs is off. The hosted game-window shell is
// Windows-only for now. See docs/migration/LINUX-PORT.md (P4, P5).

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
    if (process_host_window_.load(std::memory_order_relaxed) != nullptr) {
        SetError(error,
                 "the ARMR game-window shell is not available on Linux yet");
        return false;
    }
    const std::int32_t logical_width =
        process_initial_surface_width_.load(std::memory_order_relaxed) > 0
            ? process_initial_surface_width_.load(std::memory_order_relaxed)
            : kInitialSurfaceWidth;
    const std::int32_t logical_height =
        process_initial_surface_height_.load(std::memory_order_relaxed) > 0
            ? process_initial_surface_height_.load(std::memory_order_relaxed)
            : kInitialSurfaceHeight;
    hosted_ = false;

    auto native = std::make_unique<host_window::NativeWindow>();
    if (!host_window::Create("ARMR", logical_width, logical_height,
                             native.get(), error))
        return false;
    window_state_ = std::make_unique<NativeWindowState>();
    owner_thread_id_ = static_cast<std::uint32_t>(OwnerThreadId());
    window_ = reinterpret_cast<HWND__*>(native->sdl_window);
    surface_window_ = window_;
    native_window_ = native.release();
    const auto* window =
        static_cast<const host_window::NativeWindow*>(native_window_);

    const auto get_platform_display =
        reinterpret_cast<PFNEGLGETPLATFORMDISPLAYEXTPROC>(
            eglGetProcAddress("eglGetPlatformDisplayEXT"));
    display_ = get_platform_display != nullptr
                   ? get_platform_display(
                         static_cast<EGLenum>(window->egl_platform),
                         window->egl_native_display, nullptr)
                   : eglGetDisplay(reinterpret_cast<EGLNativeDisplayType>(
                         window->egl_native_display));
    EGLint major = 0;
    EGLint minor = 0;
    if (display_ == EGL_NO_DISPLAY ||
        eglInitialize(display_, &major, &minor) != EGL_TRUE) {
        SetError(error, "native GLES could not initialize the system EGL "
                        "display (is a GPU or Mesa driver installed?)");
        display_ = EGL_NO_DISPLAY;
        DestroyHostObjects();
        return false;
    }
    if (eglBindAPI(EGL_OPENGL_ES_API) != EGL_TRUE) {
        SetError(error, "native GLES could not bind the OpenGL ES API");
        DestroyHostObjects();
        return false;
    }
    // The pbuffer bit lets the guest-surface imports make per-thread
    // pbuffers with the same config, as they do on ANGLE.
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
        SetError(error, "native GLES could not choose an EGL window config");
        DestroyHostObjects();
        return false;
    }
    surface_ = eglCreateWindowSurface(
        display_, config_,
        static_cast<EGLNativeWindowType>(window->egl_native_window), nullptr);
    if (surface_ == EGL_NO_SURFACE) {
        SetError(error, "native GLES could not create its EGL window surface");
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
        SetError(error, "native GLES could not verify its bounded EGL surface");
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
        SetError(error, "native GLES could not create its EGL ES2 context");
        DestroyHostObjects();
        return false;
    }
    if (eglMakeCurrent(display_, surface_, surface_, rendering_context_) !=
        EGL_TRUE) {
        SetError(error, "native GLES could not make its EGL context current");
        DestroyHostObjects();
        return false;
    }
    // Vsync where the driver offers it; frame pacing does not depend on it.
    if (eglSwapInterval(display_, 1) != EGL_TRUE) {
        std::fprintf(stderr, "ISOMR_EGL_SWAP_INTERVAL unsupported=1\n");
        std::fflush(stderr);
    }
    GLboolean initial_depth_mask = GL_FALSE;
    ClearGlErrors();
    glGetBooleanv(GL_DEPTH_WRITEMASK, &initial_depth_mask);
    glDepthMask(GL_TRUE);
    glClearDepthf(1.0F);
    glClear(GL_DEPTH_BUFFER_BIT);
    glDepthMask(initial_depth_mask);
    if (!CheckGlCall("initial EGL depth clear", error)) {
        DestroyHostObjects();
        return false;
    }
    ClearGlErrors();
    glViewport(0, 0, static_cast<GLsizei>(surface_width_),
               static_cast<GLsizei>(surface_height_));
    if (!CheckGlCall("initial EGL viewport", error)) {
        DestroyHostObjects();
        return false;
    }
    gdi_present_ = false;
    std::fprintf(stderr, "ISOMR_GDI_PRESENT active=0\n");
    const char* renderer =
        reinterpret_cast<const char*>(glGetString(GL_RENDERER));
    hardware_accelerated_ =
        renderer == nullptr || (std::strstr(renderer, "llvmpipe") == nullptr &&
                                std::strstr(renderer, "softpipe") == nullptr);
    std::fprintf(stderr, "ISOMR_EGL_RENDERER name=%s hardware=%d\n",
                 renderer != nullptr ? renderer : "?",
                 hardware_accelerated_ ? 1 : 0);
    std::fflush(stderr);
    SDL_StartTextInput();
    initialized_ = true;
    return true;
}

bool NativeGles::Show(std::string* error) {
    if (!initialized_ || shutdown_ || window_ == nullptr) {
        SetError(error, "native GLES window is unavailable");
        return false;
    }
    if (owner_thread_id_ != OwnerThreadId()) {
        SetError(error, "native GLES window belongs to a different thread");
        return false;
    }
    SDL_ShowWindow(SdlWindow(window_));
    if ((SDL_GetWindowFlags(SdlWindow(window_)) & SDL_WINDOW_SHOWN) == 0) {
        SetError(error, "native GLES could not show its window");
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
    // The same path a click on the window's close button takes.
    SDL_Event event{};
    event.type = SDL_WINDOWEVENT;
    event.window.windowID = SDL_GetWindowID(SdlWindow(window_));
    event.window.event = SDL_WINDOWEVENT_CLOSE;
    HandleSdlEvent(SdlWindow(window_), window_state_.get(), event);
    if (!window_state_->close_requested) {
        SetError(error,
                 "native GLES close request was not accepted by its window");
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
    SDL_Event event;
    while (SDL_PollEvent(&event) == 1)
        HandleSdlEvent(SdlWindow(window_), window_state_.get(), event);
    if (!window_state_->input_error.empty()) {
        SetError(error, window_state_->input_error);
        return false;
    }
    return true;
}

bool NativeGles::window_visible() const {
    return initialized_ && !shutdown_ && window_ != nullptr &&
           (SDL_GetWindowFlags(SdlWindow(window_)) & SDL_WINDOW_SHOWN) != 0;
}

bool NativeGles::DestroyHostObjects(std::string* error) {
    const bool owns_host_objects =
        window_state_ != nullptr || window_ != nullptr ||
        display_ != EGL_NO_DISPLAY || surface_ != EGL_NO_SURFACE ||
        rendering_context_ != EGL_NO_CONTEXT;
    if (owns_host_objects &&
        (owner_thread_id_ == 0 || owner_thread_id_ != OwnerThreadId())) {
        SetError(error,
                 "native GLES host teardown requires its owner thread");
        return false;
    }
    if (display_ != EGL_NO_DISPLAY &&
        eglGetCurrentContext() == rendering_context_) {
        if (eglMakeCurrent(display_, EGL_NO_SURFACE, EGL_NO_SURFACE,
                           EGL_NO_CONTEXT) != EGL_TRUE) {
            SetError(error, "native GLES could not clear its context during "
                            "host teardown");
            return false;
        }
    }
    if (display_ != EGL_NO_DISPLAY && rendering_context_ != EGL_NO_CONTEXT) {
        if (eglDestroyContext(display_, rendering_context_) != EGL_TRUE) {
            SetError(error, "native GLES could not destroy its EGL context");
            return false;
        }
        rendering_context_ = EGL_NO_CONTEXT;
    }
    if (display_ != EGL_NO_DISPLAY && surface_ != EGL_NO_SURFACE) {
        if (eglDestroySurface(display_, surface_) != EGL_TRUE) {
            SetError(error, "native GLES could not destroy its EGL surface");
            return false;
        }
        surface_ = EGL_NO_SURFACE;
    }
    {
        std::scoped_lock lock(guest_egl_mutex_);
        for (const auto& entry : guest_render_contexts_) {
            if (entry.second != EGL_NO_CONTEXT &&
                entry.second != rendering_context_)
                (void)eglDestroyContext(display_, entry.second);
        }
        for (const auto& entry : guest_render_surfaces_) {
            if (entry.second != EGL_NO_SURFACE && entry.second != surface_)
                (void)eglDestroySurface(display_, entry.second);
        }
        guest_render_contexts_.clear();
        guest_render_surfaces_.clear();
    }
    surface_width_ = 0;
    surface_height_ = 0;
    if (display_ != EGL_NO_DISPLAY) {
        if (eglTerminate(display_) != EGL_TRUE) {
            SetError(error, "native GLES could not terminate its EGL display");
            return false;
        }
        display_ = EGL_NO_DISPLAY;
    }
    if (native_window_ != nullptr) {
        SDL_StopTextInput();
        auto* window = static_cast<host_window::NativeWindow*>(native_window_);
        host_window::Destroy(window);
        delete window;
        native_window_ = nullptr;
    }
    window_ = nullptr;
    surface_window_ = nullptr;
    window_state_.reset();
    hardware_accelerated_ = false;
    owner_thread_id_ = 0;
    return true;
}
