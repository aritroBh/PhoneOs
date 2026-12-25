//! Compiles the few lines of C++ between Rust and llama.cpp (`src/llama/shim.cpp`) and between
//! Rust and Accelerate (`src/llama/accelerate.cpp`), when the feature `llama` is on.

fn main() -> Result<(), String> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/llama/shim.cpp");
    println!("cargo:rerun-if-changed=src/llama/accelerate.cpp");
    #[cfg(feature = "llama")]
    shim()?;
    Ok(())
}

#[cfg(feature = "llama")]
fn shim() -> Result<(), String> {
    // llama-cpp-sys-2 tells its dependents one directory of its build, `<out>/lib/cmake`;
    // llama.cpp's headers, of exactly the version that is linked, are in `<out>/include`.
    let cmake = std::env::var_os("DEP_LLAMA_GGML_CMAKE_DIR")
        .ok_or("llama-cpp-sys-2 did not say where it was built")?;
    let built = std::path::Path::new(&cmake).join("../..");
    let include = built.join("include");
    // What a model would take of the memory is told only by headers llama.cpp does not
    // install. CMake noted where the source is.
    let cache = built.join("build/CMakeCache.txt");
    let source = std::fs::read_to_string(&cache)
        .map_err(|e| format!("{}: {e}", cache.display()))?
        .lines()
        .find_map(|line| line.strip_prefix("CMAKE_HOME_DIRECTORY:INTERNAL="))
        .map(|home| std::path::Path::new(home).join("src"))
        .ok_or_else(|| format!("no source folder in {}", cache.display()))?;
    for header in [
        include.join("llama.h"),
        source.join("llama-ext.h"),
        source.join("llama-model.h"),
    ] {
        if !header.is_file() {
            return Err(format!("{} is missing", header.display()));
        }
    }
    let apple = std::env::var("CARGO_CFG_TARGET_VENDOR").is_ok_and(|vendor| vendor == "apple");
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .file("src/llama/shim.cpp")
        .file("src/llama/accelerate.cpp")
        .include(include)
        // As a system folder: its own warnings are not ours.
        .flag("-isystem")
        .flag(source.display().to_string())
        // Not for the app: the Xcode of whoever installs it may be newer and warn about more.
        .warnings_into_errors(!apple)
        // The C++ library is linked once, by llama-cpp-sys-2.
        .cpp_link_stdlib(None)
        .compile("jarvis_llm_shim");
    Ok(())
}
