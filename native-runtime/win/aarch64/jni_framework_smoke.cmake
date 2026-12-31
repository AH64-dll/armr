# Register the same SDK-free host evidence on Linux and Windows. The ARM64
# game is tested separately; no JIT, display, physical device or network is
# used by this executable.
function(armr_add_jni_framework_smoke runtime jvm classes)
    add_executable(ArmrJniFrameworkSmoke guest_jni_framework_smoke.cpp)
    target_compile_features(ArmrJniFrameworkSmoke PRIVATE cxx_std_20)
    target_link_libraries(ArmrJniFrameworkSmoke PRIVATE ${runtime})
    add_dependencies(ArmrJniFrameworkSmoke ArmrProbeClasses)
    if(MSVC)
        target_compile_options(ArmrJniFrameworkSmoke PRIVATE /W4 /WX)
    else()
        target_compile_options(ArmrJniFrameworkSmoke PRIVATE -Wall -Wextra)
    endif()
    add_test(NAME jni-framework-offline COMMAND ArmrJniFrameworkSmoke
        "${CMAKE_CURRENT_SOURCE_DIR}/../../../games/lib/play-services-absent.compat"
        "${jvm}" "${classes}")
    set_tests_properties(jni-framework-offline PROPERTIES TIMEOUT 60)
endfunction()
