// How many threads Apple's Accelerate uses. In a file of its own, so that its many names do not
// meet llama.cpp's.

#if defined(__APPLE__)
#include <Accelerate/Accelerate.h>
#endif

// Leaves the number of threads to Accelerate for the matrix products asked for on this thread
// from now on, or keeps them on it. Accelerate notes it for each thread by itself. False when
// there is nothing to set: on other systems, and before iOS 18.
extern "C" bool jarvis_llm_accelerate_spreads(bool spreads) {
#if defined(__APPLE__)
    if (__builtin_available(iOS 18.0, macOS 15.0, *)) {
        return BLASSetThreading(spreads ? BLAS_THREADING_MULTI_THREADED : BLAS_THREADING_SINGLE_THREADED) == 0;
    }
#endif
    (void) spreads;
    return false;
}
