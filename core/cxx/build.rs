//! Generates the bridge's C++ (compiled into this library) and its header. When `STICKLER_CXX_INCLUDE` is set (CMake
//! sets it), the headers are copied there too, as `stickler/core.h` and `rust/cxx.h`, for the app to include.
fn main() {
    cxx_build::bridge("src/lib.rs").std("c++20").compile("stickler-core-cxx-bridge");
    println!("cargo:rerun-if-changed=src/lib.rs");
    println!("cargo:rerun-if-env-changed=STICKLER_CXX_INCLUDE");
    let Ok(to) = std::env::var("STICKLER_CXX_INCLUDE") else { return };
    let from = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("cxxbridge/include");
    let to = std::path::PathBuf::from(to);
    for (src, dst) in [("stickler-core-cxx/src/lib.rs.h", "stickler/core.h"), ("rust/cxx.h", "rust/cxx.h")] {
        let dst = to.join(dst);
        std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
        std::fs::copy(from.join(src), &dst).unwrap_or_else(|e| panic!("copying {src}: {e}"));
    }
}
