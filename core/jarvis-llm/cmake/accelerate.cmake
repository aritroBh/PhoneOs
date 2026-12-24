# Turns Apple's Accelerate on in llama.cpp. CMake reads this file right after llama.cpp's
# project() when CMAKE_PROJECT_INCLUDE names it (jarvis-ffi/scripts/build-xcframework.sh).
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
