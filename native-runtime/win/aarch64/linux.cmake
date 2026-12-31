# Linux build of the ARMR native runtime core. Included by CMakeLists.txt
# when the host is not Windows; the Windows build below that point is not
# used here. See docs/migration/LINUX-PORT.md for what is ported so far.
#
# Builds:
#   ArmrRuntimeCore         static library: loader, guest memory, bionic
#                           (files, threads, time, sync, process), JNI,
#                           OpenSL ES, Lua scripts, codec hosts
#   ArmrAarch64Smoke        Dynarmic runs synthetic AArch64 code
#   ArmrBionicFilesSmoke    guest file system on the real host file system
#   ArmrBionicWaitableTimerSmoke  guest nanosleep timer
#   ArmrHostPlatformSmoke   the host layer (time, memory, threads, env)
#   ArmrNativeGlesSmoke     guest GLES on the system EGL/GLES in an SDL2
#                           window (runs under xvfb-run when no display)
#   ArmrCtrEntryProbe       the profile-driven game host (--game <id>);
#                           `armr run` starts it
#
# Graphics use the system EGL and OpenGL ES (Mesa or the GPU vendor's
# driver) and an SDL2 window instead of ANGLE and Win32. Not yet on Linux:
# the ARMR game-window shell (ui/game_window.cpp, ui/chat_head_overlay.cpp)
# and the Candy Crush host (candy_entry_probe.cpp).
#
# Inputs:
#   ISOMR_DYNARMIC_SOURCE       Dynarmic checkout at the pinned commit
#   ISOMR_RAPIDJSON110_INCLUDE_DIR  optional; system RapidJSON otherwise
# System packages (Debian/Ubuntu names): libluajit-5.1-dev libvorbis-dev
# rapidjson-dev libboost-dev default-jdk-headless (for jni.h) pkg-config
# libsdl2-dev libegl-dev libgles-dev; xvfb and Mesa (libegl-mesa0
# libgl1-mesa-dri) to run the graphics test without a desktop.

if(NOT DEFINED ISOMR_DYNARMIC_SOURCE)
    message(FATAL_ERROR "ISOMR_DYNARMIC_SOURCE is required")
endif()

option(ISOMR_BUILD_OWNED_DYNARMIC_FFI
    "Build the opt-in Rust-owned Dynarmic CPU bridge shared library" OFF)
if(ISOMR_BUILD_OWNED_DYNARMIC_FFI)
    # This option links the existing Dynarmic static archive into a shared
    # library. Set PIC before Dynarmic and its bundled static targets exist.
    set(CMAKE_POSITION_INDEPENDENT_CODE ON)
endif()

find_package(PkgConfig REQUIRED)
pkg_check_modules(ISOMR_LUAJIT REQUIRED IMPORTED_TARGET luajit)
pkg_check_modules(ISOMR_VORBISFILE REQUIRED IMPORTED_TARGET vorbisfile)
pkg_check_modules(ISOMR_EGL REQUIRED IMPORTED_TARGET egl)
pkg_check_modules(ISOMR_GLES REQUIRED IMPORTED_TARGET glesv2)
pkg_check_modules(ISOMR_SDL2 REQUIRED IMPORTED_TARGET sdl2)
find_package(Threads REQUIRED)
find_package(JNI REQUIRED COMPONENTS JVM)
find_package(Java REQUIRED COMPONENTS Runtime)

if(ISOMR_RAPIDJSON110_INCLUDE_DIR)
    set(isomr_rapidjson_include "${ISOMR_RAPIDJSON110_INCLUDE_DIR}")
else()
    find_path(isomr_rapidjson_include rapidjson/document.h REQUIRED)
endif()

set(BUILD_TESTING OFF CACHE BOOL "" FORCE)
set(DYNARMIC_TESTS OFF CACHE BOOL "" FORCE)
set(DYNARMIC_USE_LLVM OFF CACHE BOOL "" FORCE)
set(DYNARMIC_USE_BUNDLED_EXTERNALS ON CACHE BOOL "" FORCE)
add_subdirectory("${ISOMR_DYNARMIC_SOURCE}" dynarmic-build)
# GCC 13 reports a false stringop-overread in Dynarmic's x64 emitter, and
# Dynarmic builds with -Werror.
if(CMAKE_CXX_COMPILER_ID STREQUAL "GNU")
    target_compile_options(dynarmic PRIVATE -Wno-error=stringop-overread)
endif()

add_executable(ArmrAarch64Smoke aarch64_smoke.cpp)
target_compile_features(ArmrAarch64Smoke PRIVATE cxx_std_20)
target_link_libraries(ArmrAarch64Smoke PRIVATE dynarmic)

if(ISOMR_BUILD_OWNED_DYNARMIC_FFI)
    # Reuse the already-created dynarmic target; do not add a second Dynarmic
    # build through native/dynarmic-ffi/CMakeLists.txt.
    add_library(armr_dynarmic_owned SHARED
        ../../../native/dynarmic-ffi/owned.cpp)
    target_compile_features(armr_dynarmic_owned PRIVATE cxx_std_20)
    target_compile_definitions(armr_dynarmic_owned PRIVATE ARMR_BUILDING_OWNED)
    target_link_libraries(armr_dynarmic_owned PRIVATE dynarmic)
endif()

include("${CMAKE_CURRENT_LIST_DIR}/rust.cmake")
add_library(ArmrRuntimeCore STATIC
    dynarmic_adapter.cpp
    native_profile.cpp
    ../../../games/ctr.diagnostics.cpp
    rust_dl.cpp
    bionic_jumps.cpp
    bionic_runtime.cpp
    rust_sync.cpp
    native_workers.cpp
    native_timer.cpp
    candy_webp_host.cpp
    candy_vorbis_host.cpp
    candy_rapidjson_host.cpp
    pvz_inflate_host.cpp
    rust_modules.cpp
    candy_entry_bridge.cpp
    rust_elf.cpp
    game_profile.cpp
    game_script.cpp
    guest_function_table.cpp
    rust_memory.cpp
    guest_jni.cpp
    host_audio.cpp
    native_aaudio.cpp
    host_platform.cpp
    rust_registry.cpp
    host_window_sdl.cpp
    native_gles.cpp
    native_opensles.cpp)
target_compile_features(ArmrRuntimeCore PUBLIC cxx_std_20)
target_include_directories(ArmrRuntimeCore PUBLIC
    "${CMAKE_CURRENT_SOURCE_DIR}"
    "${CMAKE_CURRENT_SOURCE_DIR}/..")
target_include_directories(ArmrRuntimeCore SYSTEM PRIVATE
    "${isomr_rapidjson_include}")
# EGL without the X11 types: only host_window_sdl.cpp talks to X11, through
# SDL, so the X11 macros never reach the runtime's other sources.
target_compile_definitions(ArmrRuntimeCore PUBLIC EGL_NO_X11)
target_link_libraries(ArmrRuntimeCore PUBLIC
    ArmrRustRuntime
    dynarmic PkgConfig::ISOMR_LUAJIT PkgConfig::ISOMR_VORBISFILE
    PkgConfig::ISOMR_EGL PkgConfig::ISOMR_GLES PkgConfig::ISOMR_SDL2
    Threads::Threads ${CMAKE_DL_LIBS})

# Compile the same Java fixture as the Windows gate with the selected JDK.
set(armr_probe_classes "${CMAKE_CURRENT_BINARY_DIR}/java-classes")
set(armr_probe_source "${isomr_repo_root}/java-stubs/isomr/Probe.java")
add_custom_command(
    OUTPUT "${armr_probe_classes}/isomr/Probe.class"
    COMMAND "${CMAKE_COMMAND}" -E make_directory "${armr_probe_classes}"
    COMMAND "${Java_JAVA_EXECUTABLE}" -m jdk.compiler/com.sun.tools.javac.Main
            -encoding UTF-8 -d "${armr_probe_classes}" "${armr_probe_source}"
    DEPENDS "${armr_probe_source}" VERBATIM)
add_custom_target(ArmrProbeClasses DEPENDS "${armr_probe_classes}/isomr/Probe.class")
add_executable(ArmrGuestJniDesktopSmoke guest_jni_desktop_smoke.cpp)
target_link_libraries(ArmrGuestJniDesktopSmoke PRIVATE ArmrRuntimeCore)
add_dependencies(ArmrGuestJniDesktopSmoke ArmrProbeClasses)

add_executable(ArmrBionicJumpsSmoke bionic_jumps_fixture.cpp bionic_jumps_smoke.cpp)
target_link_libraries(ArmrBionicJumpsSmoke PRIVATE ArmrRuntimeCore)

add_executable(ArmrBionicFilesSmoke bionic_files_smoke.cpp)
target_link_libraries(ArmrBionicFilesSmoke PRIVATE ArmrRuntimeCore)

add_executable(ArmrBionicWaitableTimerSmoke bionic_waitable_timer_smoke.cpp)
target_link_libraries(ArmrBionicWaitableTimerSmoke PRIVATE ArmrRuntimeCore)

add_executable(ArmrHostPlatformSmoke host_platform_smoke.cpp)
target_link_libraries(ArmrHostPlatformSmoke PRIVATE ArmrRuntimeCore)

add_executable(ArmrNativeGlesSmoke native_gles_smoke.cpp)
target_link_libraries(ArmrNativeGlesSmoke PRIVATE ArmrRuntimeCore)

# Independent headless-capable fixture for actual ES3.1 compute/resource
# behavior (or explicit unsupported-profile refusal). No visible UI needed.
add_executable(ArmrNativeGlesComputeSmoke EXCLUDE_FROM_ALL native_gles_compute_smoke.cpp)
target_link_libraries(ArmrNativeGlesComputeSmoke PRIVATE ArmrRuntimeCore)
add_executable(ArmrNativeGlesSamplerSmoke EXCLUDE_FROM_ALL native_gles_sampler_smoke.cpp)
target_link_libraries(ArmrNativeGlesSamplerSmoke PRIVATE ArmrRuntimeCore)

# The same large test Windows runs: ELF loading, guest memory, libc, threads,
# JNI and the import registry against hand-made AArch64 fixtures.
add_executable(ArmrElf64Smoke elf64_smoke.cpp elf64_fixture.cpp)
target_link_libraries(ArmrElf64Smoke PRIVATE ArmrRuntimeCore)

# The profile-driven game host: ArmrCtrEntryProbe --game <id>.
add_executable(ArmrCtrEntryProbe ctr_entry_probe.cpp ctr_entry_bridge.cpp)
target_link_libraries(ArmrCtrEntryProbe PRIVATE ArmrRuntimeCore)
# Optional scoped SDL replay runner. It links exactly the production ARM64 host
# and feeds only its own explicitly offscreen SDL queue; no injection into other processes.
add_executable(ArmrTouchRehearsal EXCLUDE_FROM_ALL
    "${isomr_repo_root}/fixtures/migration/native-input/rehearse_sdl.cpp" ctr_entry_bridge.cpp)
target_link_libraries(ArmrTouchRehearsal PRIVATE ArmrRuntimeCore)
set_target_properties(ArmrTouchRehearsal PROPERTIES OUTPUT_NAME ArmrCtrEntryProbe
    RUNTIME_OUTPUT_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}/touch-rehearsal")

# Optional local virtual-controller test; separate program, not a user launch path.
add_executable(ArmrPadRehearsal EXCLUDE_FROM_ALL
    "${isomr_repo_root}/fixtures/migration/native-input/rehearse_controller.cpp" ctr_entry_bridge.cpp)
target_link_libraries(ArmrPadRehearsal PRIVATE ArmrRuntimeCore)
set_target_properties(ArmrPadRehearsal PROPERTIES OUTPUT_NAME ArmrCtrEntryProbe
    RUNTIME_OUTPUT_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}/pad-rehearsal")

foreach(isomr_target ArmrRuntimeCore ArmrBionicFilesSmoke
        ArmrBionicWaitableTimerSmoke ArmrHostPlatformSmoke
        ArmrNativeGlesSmoke ArmrNativeGlesComputeSmoke ArmrNativeGlesSamplerSmoke)
    target_compile_options(${isomr_target} PRIVATE -Wall)
endforeach()

enable_testing()
include("${CMAKE_CURRENT_SOURCE_DIR}/jni_framework_smoke.cmake")
armr_add_jni_framework_smoke(ArmrRuntimeCore "${JAVA_JVM_LIBRARY}" "${armr_probe_classes}")
# Starting the guest runtime also initializes SDL, even for a JVM probe.
add_test(NAME desktop-jni COMMAND sh -c
    "if [ -n \"$DISPLAY$WAYLAND_DISPLAY\" ]; then exec \"$@\"; else exec xvfb-run -a \"$@\"; fi"
    desktop-jni $<TARGET_FILE:ArmrGuestJniDesktopSmoke>
    "${JAVA_JVM_LIBRARY}" "${armr_probe_classes}")
set_tests_properties(desktop-jni PROPERTIES TIMEOUT 60
    ENVIRONMENT "ISOMR_ALLOW_SOFTWARE_GLES=1")
add_test(NAME aarch64 COMMAND ArmrAarch64Smoke)
add_test(NAME bionic-files COMMAND ArmrBionicFilesSmoke)
add_test(NAME bionic-waitable-timer COMMAND ArmrBionicWaitableTimerSmoke)
add_test(NAME host-platform COMMAND ArmrHostPlatformSmoke)
# Both profile fixtures initialize the graphics backend.
add_test(NAME bionic-jumps COMMAND sh -c
    "if [ -n \"$DISPLAY$WAYLAND_DISPLAY\" ]; then exec \"$0\"; else exec xvfb-run -a \"$0\"; fi"
    $<TARGET_FILE:ArmrBionicJumpsSmoke>)
set_tests_properties(bionic-jumps PROPERTIES ENVIRONMENT "ISOMR_ALLOW_SOFTWARE_GLES=1")
# Uses the desktop when there is one, otherwise a virtual X server.
add_test(NAME native-gles COMMAND sh -c
    "if [ -n \"$DISPLAY$WAYLAND_DISPLAY\" ]; then exec \"$0\"; else exec xvfb-run -a \"$0\"; fi"
    $<TARGET_FILE:ArmrNativeGlesSmoke>)
# main() holds about 1 MiB of locals; give it the stack the Windows build has.
add_test(NAME elf64 COMMAND sh -c
    "ulimit -s unlimited 2>/dev/null || ulimit -s 131072; if [ -n \"$DISPLAY$WAYLAND_DISPLAY\" ]; then exec \"$0\"; else exec xvfb-run -a \"$0\"; fi"
    $<TARGET_FILE:ArmrElf64Smoke>)
set_tests_properties(elf64 PROPERTIES
    PASS_REGULAR_EXPRESSION "ISOMR_NATIVE_BIONIC_RUNTIME=pass"
    ENVIRONMENT "ISOMR_ALLOW_SOFTWARE_GLES=1")
set_tests_properties(aarch64 PROPERTIES
    PASS_REGULAR_EXPRESSION "ISOMR_AARCH64_EXECUTION=pass")
set_tests_properties(bionic-waitable-timer PROPERTIES
    PASS_REGULAR_EXPRESSION "ISOMR_BIONIC_WAITABLE_TIMER_SMOKE=pass")
set_tests_properties(native-gles PROPERTIES
    PASS_REGULAR_EXPRESSION "ISOMR_NATIVE_GLES=pass"
    ENVIRONMENT "ISOMR_ALLOW_SOFTWARE_GLES=1")
