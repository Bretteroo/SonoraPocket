// SPDX-License-Identifier: AGPL-3.0-only

//! Compiles the pictures scripts/glsl-to-c.mjs has written, and what those
//! written by hand have done for whole rows.

use std::path::Path;

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    println!("cargo:rerun-if-changed=lanes");
    println!("cargo:rerun-if-changed=made");
    println!("cargo:rustc-check-cfg=cfg(sonora_check)");
    // Random numbers that come out alike on any machine, to hold the pictures
    // against a browser's (scripts/check-pictures.py).
    println!("cargo:rerun-if-env-changed=SONORA_CHECK");
    if std::env::var_os("SONORA_CHECK").is_some() {
        println!("cargo:rustc-cfg=sonora_check");
    }
    // No picture asks for more exactness than this gives; but a number added
    // and taken away again has to be left in its place, as the way to the
    // nearest whole number is that (lanes/functions.h). And whole numbers
    // that run over come round again, as places round a circle are to.
    let compile = |files: Vec<std::path::PathBuf>, name: &str| {
        // (Every picture that moves may have been written by hand.)
        if files.is_empty() {
            return;
        }
        cc::Build::new().files(files).include(root.join("lanes")).std("gnu11").opt_level(3).flag("-ffast-math").flag("-fno-associative-math").flag("-fwrapv").warnings(false).compile(name);
    };
    let written = |folder: &std::path::Path| {
        let list = std::fs::read_dir(folder).unwrap_or_else(|_| panic!("no pictures at {}. Run: node scripts/make-styles.mjs", folder.display()));
        let mut files: Vec<_> = list.map(|entry| entry.expect("a file").path()).filter(|path| path.extension().is_some_and(|e| e == "c")).collect();
        files.sort();
        files
    };
    compile(written(&root.join("lanes")), "sonora_rows");
    let mut kinds = vec!["moving"];
    if std::env::var_os("CARGO_FEATURE_STILL").is_some() {
        kinds.push("still");
    }
    for kind in kinds {
        compile(written(&root.join("made").join(kind)), &format!("sonora_{kind}"));
    }
}
