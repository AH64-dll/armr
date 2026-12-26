# Builds the Rust runtime modules (crates/armr-runtime) with Cargo and defines
# the target ArmrRustRuntime that the runtime library links. Used by both the
# Windows and the Linux build. Cargo decides what is out of date, so it runs
# in every build. rust-toolchain.toml pins the compiler.

get_filename_component(isomr_repo_root "${CMAKE_CURRENT_LIST_DIR}/../../.."
                       ABSOLUTE)
find_program(ISOMR_CARGO NAMES cargo
    HINTS "$ENV{CARGO_HOME}/bin" "$ENV{HOME}/.cargo/bin"
          "$ENV{USERPROFILE}/.cargo/bin")
if(NOT ISOMR_CARGO)
    message(FATAL_ERROR
        "Rust (cargo) is required; install it from https://rustup.rs")
endif()

set(isomr_rust_dir "${CMAKE_BINARY_DIR}/rust")
set(isomr_cargo_args build --locked --release -p armr-runtime
    --target-dir "${isomr_rust_dir}")
if(WIN32)
    # The C++ side is built by MSVC, so the library must have its ABI also
    # where rustup's default toolchain is a GNU one.
    set(isomr_rust_target x86_64-pc-windows-msvc)
    list(APPEND isomr_cargo_args --target ${isomr_rust_target})
    set(isomr_rust_lib
        "${isomr_rust_dir}/${isomr_rust_target}/release/armr_runtime.lib")
    # What Rust's standard library needs, from
    # `cargo rustc -- --print native-static-libs`.
    set(isomr_rust_system_libs kernel32 ntdll userenv ws2_32 dbghelp
        advapi32 cfgmgr32 user32 mincore bcrypt)
else()
    set(isomr_rust_lib "${isomr_rust_dir}/release/libarmr_runtime.a")
    set(isomr_rust_system_libs Threads::Threads ${CMAKE_DL_LIBS} m)
endif()

add_custom_target(ArmrRustRuntimeBuild
    COMMAND "${ISOMR_CARGO}" ${isomr_cargo_args}
    BYPRODUCTS "${isomr_rust_lib}"
    WORKING_DIRECTORY "${isomr_repo_root}"
    COMMENT "Building the Rust runtime modules"
    USES_TERMINAL VERBATIM)
add_library(ArmrRustRuntime STATIC IMPORTED GLOBAL)
add_dependencies(ArmrRustRuntime ArmrRustRuntimeBuild)
set_target_properties(ArmrRustRuntime PROPERTIES
    IMPORTED_LOCATION "${isomr_rust_lib}"
    INTERFACE_INCLUDE_DIRECTORIES
        "${isomr_repo_root}/crates/armr-runtime/include"
    INTERFACE_LINK_LIBRARIES "${isomr_rust_system_libs}")
