// SPDX-License-Identifier: AGPL-3.0-only

fn main() {
    // The player's Mesa and libdrm. SONORA_SYSROOT_LIB names a directory
    // that holds them when cross-building (each player's build script sets
    // it from its own).
    println!("cargo:rerun-if-env-changed=SONORA_SYSROOT_LIB");
    if let Ok(dir) = std::env::var("SONORA_SYSROOT_LIB") {
        println!("cargo:rustc-link-search=native={dir}");
    }
    for lib in ["drm", "gbm", "EGL", "GLESv2"] {
        println!("cargo:rustc-link-lib=dylib={lib}");
    }
}
