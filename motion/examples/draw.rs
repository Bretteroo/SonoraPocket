// SPDX-License-Identifier: AGPL-3.0-only

//! Draws pictures as they are told to be, for scripts/check-pictures.py to
//! hold against a browser's. `draw JOBS FOLDER`: JOBS is a JSON list, each
//! with the `picture`, a `name` for its file, and what it is told, under the
//! names Sonora's programs have for it. Each is drawn 320 by 180, the whole
//! of Sonora's screen, as raw red, green, blue, and 255.
//!
//! A picture that reads or writes past the end of what is its own stops it
//! (`Fenced`), here and, built for a player, there.

use std::path::Path;

use serde_json::Value;
use sonora_motion::glsl::{Tex, V3, v2, v3};
use sonora_motion::{Row, Stage, pictures};

const W: usize = 320;
const H: usize = 180;

fn list<const N: usize>(job: &Value, name: &str) -> [f32; N] {
    let from = job[name].as_array().unwrap_or_else(|| panic!("no {name}"));
    std::array::from_fn(|i| from[i].as_f64().expect("a number") as f32)
}

fn one(job: &Value, name: &str) -> f32 {
    job[name].as_f64().unwrap_or_else(|| panic!("no {name}")) as f32
}

fn vector(job: &Value, name: &str) -> V3 {
    let [x, y, z] = list(job, name);
    v3(x, y, z)
}

/// A texture, as the bytes the browser is given.
fn texture(job: &Value, name: &str, side: usize) -> Tex {
    let bytes: Vec<u8> = job[name].as_array().unwrap_or_else(|| panic!("no {name}")).iter().map(|v| v.as_u64().expect("a byte") as u8).collect();
    Tex::from_rgba(side, side, &bytes)
}

/// Memory that ends, block by block, at a page nobody may touch. (What a
/// compiler puts in to check addresses doesn't see what the vector unit of a
/// 32-bit ARM reads.)
#[cfg(target_os = "linux")]
mod fenced {
    use std::alloc::{GlobalAlloc, Layout};

    const PAGE: usize = 4096;
    const NOTHING: i32 = 0;
    const READ_AND_WRITE: i32 = 3;
    const OUR_OWN: i32 = 0x22;

    unsafe extern "C" {
        fn mmap(at: *mut u8, many: usize, may: i32, how: i32, file: i32, from: isize) -> *mut u8;
        fn mprotect(at: *mut u8, many: usize, may: i32) -> i32;
        fn munmap(at: *mut u8, many: usize) -> i32;
    }

    struct Fenced;

    #[global_allocator]
    static FENCED: Fenced = Fenced;

    /// How many bytes of whole pages a block has.
    fn pages(block: Layout) -> usize {
        block.size().max(1).next_multiple_of(PAGE)
    }

    // SAFETY: each block has pages of its own, of which it is the end, or as
    // near to it as it may lie. It is less than a page from their start, so
    // that is where they are found again.
    unsafe impl GlobalAlloc for Fenced {
        unsafe fn alloc(&self, block: Layout) -> *mut u8 {
            let own = pages(block);
            unsafe {
                let at = mmap(std::ptr::null_mut(), own + PAGE, READ_AND_WRITE, OUR_OWN, -1, 0);
                if at.addr() == usize::MAX || mprotect(at.add(own), PAGE, NOTHING) != 0 {
                    return std::ptr::null_mut();
                }
                at.add((own - block.size()) & !(block.align() - 1))
            }
        }

        unsafe fn dealloc(&self, at: *mut u8, block: Layout) {
            unsafe { munmap(at.map_addr(|at| at & !(PAGE - 1)), pages(block) + PAGE) };
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let jobs: Value = serde_json::from_str(&std::fs::read_to_string(&args[1]).expect("the jobs")).expect("JSON");
    for job in jobs.as_array().expect("a list") {
        let name = job["picture"].as_str().expect("a picture");
        let Some(picture) = pictures::get(name) else {
            eprintln!("no picture {name}");
            continue;
        };
        let (cover, sleeve, was) = (texture(job, "cover", 32), texture(job, "sleeve", 128), texture(job, "sleeveWas", 128));
        let none = Tex::default();
        let hours: [f32; 2] = list(job, "hours");
        let (mv, place) = (list(job, "move"), one(job, "place"));
        let mut stage = Stage {
            screen: (W as u32, H as u32),
            time: one(job, "time"),
            hours: v2(hours[0], hours[1]),
            sun: vector(job, "sun"),
            page: list(job, "page"),
            mv,
            place,
            art: list(job, "art"),
            ring: list(job, "ring"),
            spin: one(job, "spin"),
            seed: one(job, "seed"),
            tune: list(job, "tune"),
            look: list(job, "look"),
            rim: list(job, "rim"),
            ground: vector(job, "ground"),
            c: std::array::from_fn(|i| vector(job, &format!("c{i}"))),
            cover: &cover,
            cover_look: list(job, "coverLook"),
            sleeve: &sleeve,
            sleeve_was: &was,
            photo: &none,
            gray: None,
            photo_lod: 0.0,
            photo_on: 0.0,
            prep: None,
            pan: v2(0.0, 70.0 * (2.0 * place - 1.0)),
            wheel: sonora_motion::WHEEL,
        };
        picture.prepare(&mut stage);
        let mut rgba = vec![255u8; W * H * 4];
        for (y, row) in rgba.chunks_exact_mut(W * 4).enumerate() {
            picture.row(&stage, &mut Row { y: (y as f32 + 0.5) * 2.5, x: 1.25, step: 2.5, rgba: row });
        }
        std::fs::write(Path::new(&args[2]).join(format!("{}.rgba", job["name"].as_str().expect("a name"))), rgba).expect("written");
    }
}
