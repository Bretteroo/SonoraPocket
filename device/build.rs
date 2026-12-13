// SPDX-License-Identifier: AGPL-3.0-only

fn main() {
    // The player's Mesa and libdrm. Y2_SYSROOT_LIB names a directory that
    // holds them when cross-building.
    println!("cargo:rerun-if-env-changed=Y2_SYSROOT_LIB");
    if let Ok(dir) = std::env::var("Y2_SYSROOT_LIB") {
        println!("cargo:rustc-link-search=native={dir}");
    }
    for lib in ["drm", "gbm", "EGL", "GLESv2"] {
        println!("cargo:rustc-link-lib=dylib={lib}");
    }
    println!("cargo:rustc-link-arg=-Wl,--allow-shlib-undefined");
}
