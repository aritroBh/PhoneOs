//! Compiles `src/llama/shim.cpp`, the few lines of C++ between Rust and llama.cpp, when the
//! feature `llama` is on.

fn main() -> Result<(), String> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/llama/shim.cpp");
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
    let include = std::path::Path::new(&cmake).join("../../include");
    if !include.join("llama.h").is_file() {
        return Err(format!("no llama.h in {}", include.display()));
    }
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .file("src/llama/shim.cpp")
        .include(include)
        .warnings_into_errors(true)
        // The C++ library is linked once, by llama-cpp-sys-2.
        .cpp_link_stdlib(None)
        .compile("jarvis_llm_shim");
    Ok(())
}
