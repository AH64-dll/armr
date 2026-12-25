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
#
# Not yet on Linux (Windows-only for now): native_gles.cpp (graphics),
# ui/game_window.cpp and ui/chat_head_overlay.cpp (window), the game probes
# and the smokes that need a window.
#
# Inputs:
#   ISOMR_DYNARMIC_SOURCE       Dynarmic checkout at the pinned commit
#   ISOMR_RAPIDJSON110_INCLUDE_DIR  optional; system RapidJSON otherwise
# System packages (Debian/Ubuntu names): libluajit-5.1-dev libvorbis-dev
# rapidjson-dev libboost-dev default-jdk-headless (for jni.h) pkg-config.

if(NOT DEFINED ISOMR_DYNARMIC_SOURCE)
    message(FATAL_ERROR "ISOMR_DYNARMIC_SOURCE is required")
endif()

find_package(PkgConfig REQUIRED)
pkg_check_modules(ISOMR_LUAJIT REQUIRED IMPORTED_TARGET luajit)
pkg_check_modules(ISOMR_VORBISFILE REQUIRED IMPORTED_TARGET vorbisfile)
find_package(Threads REQUIRED)
find_package(JNI REQUIRED COMPONENTS JVM)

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

add_library(ArmrRuntimeCore STATIC
    aarch64_guest_session.cpp
    aarch64_profile_runtime.cpp
    bionic_atexit.cpp
    bionic_assets.cpp
    bionic_dynamic_loader.cpp
    bionic_files.cpp
    bionic_format.cpp
    bionic_locales.cpp
    bionic_log.cpp
    bionic_jumps.cpp
    bionic_math.cpp
    bionic_numbers.cpp
    bionic_memory.cpp
    bionic_mappings.cpp
    bionic_memory_ops.cpp
    bionic_process.cpp
    bionic_properties.cpp
    bionic_random.cpp
    bionic_stdio.cpp
    bionic_runtime.cpp
    bionic_signals.cpp
    bionic_sync.cpp
    bionic_thread_state.cpp
    bionic_threads.cpp
    bionic_time.cpp
    bionic_tls.cpp
    candy_webp_host.cpp
    candy_vorbis_host.cpp
    candy_rapidjson_host.cpp
    pvz_inflate_host.cpp
    candy_entry_bridge.cpp
    elf64_loader.cpp
    elf64_modules.cpp
    game_profile.cpp
    game_script.cpp
    guest_address_space.cpp
    guest_function_table.cpp
    guest_heap.cpp
    guest_jni.cpp
    host_audio.cpp
    host_platform.cpp
    import_registry.cpp
    native_opensles.cpp)
target_compile_features(ArmrRuntimeCore PUBLIC cxx_std_20)
target_include_directories(ArmrRuntimeCore PUBLIC
    "${CMAKE_CURRENT_SOURCE_DIR}"
    "${CMAKE_CURRENT_SOURCE_DIR}/..")
target_include_directories(ArmrRuntimeCore SYSTEM PUBLIC
    ${JNI_INCLUDE_DIRS})
target_include_directories(ArmrRuntimeCore SYSTEM PRIVATE
    "${isomr_rapidjson_include}")
target_link_libraries(ArmrRuntimeCore PUBLIC
    dynarmic PkgConfig::ISOMR_LUAJIT PkgConfig::ISOMR_VORBISFILE
    Threads::Threads ${CMAKE_DL_LIBS})

add_executable(ArmrBionicFilesSmoke bionic_files_smoke.cpp)
target_link_libraries(ArmrBionicFilesSmoke PRIVATE ArmrRuntimeCore)

add_executable(ArmrBionicWaitableTimerSmoke bionic_waitable_timer_smoke.cpp)
target_link_libraries(ArmrBionicWaitableTimerSmoke PRIVATE ArmrRuntimeCore)

add_executable(ArmrHostPlatformSmoke host_platform_smoke.cpp)
target_link_libraries(ArmrHostPlatformSmoke PRIVATE ArmrRuntimeCore)

foreach(isomr_target ArmrRuntimeCore ArmrBionicFilesSmoke
        ArmrBionicWaitableTimerSmoke ArmrHostPlatformSmoke)
    target_compile_options(${isomr_target} PRIVATE -Wall)
endforeach()

enable_testing()
add_test(NAME aarch64 COMMAND ArmrAarch64Smoke)
add_test(NAME bionic-files COMMAND ArmrBionicFilesSmoke)
add_test(NAME bionic-waitable-timer COMMAND ArmrBionicWaitableTimerSmoke)
add_test(NAME host-platform COMMAND ArmrHostPlatformSmoke)
set_tests_properties(aarch64 PROPERTIES
    PASS_REGULAR_EXPRESSION "ISOMR_AARCH64_EXECUTION=pass")
set_tests_properties(bionic-waitable-timer PROPERTIES
    PASS_REGULAR_EXPRESSION "ISOMR_BIONIC_WAITABLE_TIMER_SMOKE=pass")
