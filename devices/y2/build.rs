// SPDX-License-Identifier: AGPL-3.0-only

fn main() {
    // The player's Mesa leans on libraries the linker need not find; a
    // library crate's link arguments do not reach the program, so the
    // program's own build script gives this one.
    println!("cargo:rustc-link-arg-bins=-Wl,--allow-shlib-undefined");
}
