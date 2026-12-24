# What Jarvis changes in the build of llama.cpp. CMake reads this file after each project() of
# llama.cpp when CMAKE_PROJECT_INCLUDE names it (jarvis-ffi/scripts/build-xcframework.sh).

# 1. Apple's Accelerate on.
#
# llama.cpp uses Accelerate by default on Apple systems, for matrix products of 32 tokens and
# more: it reaches the processor's matrix unit, and prompts are read 4 to 9 times faster
# (docs/research/iphone/cpu-speed.md). The build script of the Rust bindings switches it off
# for every Apple target, after the options it takes from the environment. So the option is
# set here, where llama.cpp has not read it yet and the script has no word any more.
#
# JARVIS_BLAS_VENDOR names another library than Apple's, for tests on Linux (OpenBLAS).
if(DEFINED ENV{JARVIS_BLAS_VENDOR})
    set(jarvis_blas_vendor "$ENV{JARVIS_BLAS_VENDOR}")
else()
    set(jarvis_blas_vendor "Apple")
endif()
set(GGML_BLAS ON CACHE BOOL "set by jarvis-llm" FORCE)
set(GGML_BLAS_VENDOR "${jarvis_blas_vendor}" CACHE STRING "set by jarvis-llm" FORCE)

# 2. The memory of a closed model leaves the app's count.
#
# iOS 27 goes on counting what posix_memalign gave after it was freed: about 500 MB more after a
# model was closed and opened again (docs/research/iphone/memory.md). What vm_allocate gave it
# does not. llama.cpp asks vm_allocate on macOS only; from 2 November 2026 on it does so on every
# Apple system, but the bindings have an older one. So ggml.c is compiled from a copy in which
# its two questions "is this macOS?" ask for any Apple system. When the bindings bring the new
# llama.cpp this stops the build, and can go.
function(jarvis_vm_allocate)
    get_target_property(folder ggml-base SOURCE_DIR)
    get_target_property(sources ggml-base SOURCES)
    file(READ "${folder}/ggml.c" code)
    string(REGEX MATCHALL "#elif TARGET_OS_OSX\n" questions "${code}")
    list(LENGTH questions found)
    if(NOT found EQUAL 2 OR NOT "ggml.c" IN_LIST sources)
        message(FATAL_ERROR "ggml.c asks ${found} times for macOS, not twice: does llama.cpp use "
            "vm_allocate on iOS by now? See ${CMAKE_CURRENT_FUNCTION_LIST_FILE}")
    endif()
    string(REPLACE "#elif TARGET_OS_OSX\n" "#elif defined(__APPLE__)\n" code "${code}")
    set(copy "${CMAKE_BINARY_DIR}/jarvis/ggml.c")
    file(WRITE "${copy}" "${code}")
    list(TRANSFORM sources REPLACE "^ggml\\.c$" "${copy}")
    set_target_properties(ggml-base PROPERTIES SOURCES "${sources}")
endfunction()
# llama.cpp has several projects, one in another; once is enough, when all of them are read.
if(CMAKE_CURRENT_SOURCE_DIR STREQUAL CMAKE_SOURCE_DIR)
    cmake_language(DEFER CALL jarvis_vm_allocate)
    # Kept in CMake's notes, where build-xcframework.sh looks how an older build was made.
    set(JARVIS_VM_ALLOCATE ON CACHE BOOL "set by jarvis-llm" FORCE)
endif()
