// SPDX-License-Identifier: AGPL-3.0-only

//! The Doom program (doom/, under the GNU GPL, beside this binary as
//! `sonora-doom`): started and stopped, its frames read from the file it
//! draws into, and the app's messages written to its standard input.
//! The layout of the file is described in doom/sonora/doomgeneric_sonora.c.

use std::fs::File;
use std::io::{Read, Write};
use std::sync::Arc;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

use sonora_ui::doom::{Message, HEIGHT, WIDTH};
use sonora_ui::image::Image;

use crate::audio::Stream;

const HEADER: usize = 64;
const BYTES: usize = HEADER + (WIDTH * HEIGHT * 4) as usize;
/// The program, beside this binary.
pub fn program() -> Option<PathBuf> {
    let path = std::env::current_exe().ok()?.parent()?.join("sonora-doom");
    path.is_file().then_some(path)
}

pub struct Doom {
    /// The game's sound, as it writes it to its standard output.
    pub sound: Arc<Stream>,
    child: Child,
    input: Option<ChildStdin>,
    /// The file the frames go through, in the app's scratch folder.
    frame_file: PathBuf,
    map: *mut u8,
    frames: u32,
}

impl Doom {
    /// Start the game on the data file the backend keeps under `data`.
    /// Saved games and the game's settings go in the same folder.
    pub fn start(data: &Path, scratch: &Path, gain: f32) -> Result<Doom, String> {
        let program = program().ok_or("sonora-doom is not installed")?;
        let folder = data.join("doom");
        let wad = folder.join("doom1.wad");
        if !wad.is_file() {
            return Err(format!("{} is missing", wad.display()));
        }
        // The file is made here first, so it can be mapped before the
        // game has written to it; the game sizes it again, to the same.
        let frame_file = scratch.join("sonora-doom.frame");
        let _ = std::fs::create_dir_all(scratch);
        let _ = std::fs::remove_file(&frame_file);
        let file = File::options().read(true).write(true).create(true).truncate(true).open(&frame_file).map_err(|e| format!("{}: {e}", frame_file.display()))?;
        file.set_len(BYTES as u64).map_err(|e| e.to_string())?;
        let map = unsafe { libc::mmap(std::ptr::null_mut(), BYTES, libc::PROT_READ, libc::MAP_SHARED, file.as_raw_fd(), 0) };
        if map == libc::MAP_FAILED {
            return Err("cannot map the frame file".into());
        }
        let child = Command::new(&program)
            .arg("-iwad")
            .arg(&wad)
            .arg("-frame")
            .arg(&frame_file)
            .arg("-dir")
            .arg(&folder)
            .current_dir(&folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn();
        let mut child = match child {
            Ok(child) => child,
            Err(error) => {
                unsafe { libc::munmap(map, BYTES) };
                return Err(format!("{}: {error}", program.display()));
            }
        };
        let input = child.stdin.take();
        let sound = Stream::new(gain);
        if let Some(mut out) = child.stdout.take() {
            let sound = sound.clone();
            std::thread::spawn(move || {
                let mut buffer = vec![0u8; 16 * 1024];
                let mut carry: Vec<u8> = Vec::new();
                while let Ok(n) = out.read(&mut buffer) {
                    if n == 0 {
                        break;
                    }
                    carry.extend_from_slice(&buffer[..n]);
                    let whole = carry.len() / 4 * 4;
                    sound.push(&carry[..whole]);
                    carry.drain(..whole);
                }
            });
        }
        Ok(Doom { sound, child, input, frame_file, map: map as *mut u8, frames: 0 })
    }

    /// The newest frame, if one came since the last: the picture, what the
    /// game shows, and the name a saved game is being given.
    pub fn frame(&mut self) -> Option<(Image, u32, String)> {
        let bytes = unsafe { std::slice::from_raw_parts(self.map, BYTES) };
        if &bytes[0..4] != b"SDF1" {
            return None;
        }
        let word = |at: usize| u32::from_ne_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
        let count = unsafe { std::ptr::read_volatile(self.map.add(4) as *const u32) };
        if count == self.frames {
            return None;
        }
        std::sync::atomic::fence(std::sync::atomic::Ordering::Acquire);
        self.frames = count;
        let state = word(8);
        let name_bytes = &bytes[16..HEADER];
        let end = name_bytes.iter().position(|b| *b == 0).unwrap_or(name_bytes.len());
        let name = String::from_utf8_lossy(&name_bytes[..end]).into_owned();
        let mut rgba = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
        for px in bytes[HEADER..].chunks_exact(4) {
            // 0x00RRGGBB, little-endian: blue first.
            rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
        }
        Some((Image { w: WIDTH, h: HEIGHT, rgba }, state, name))
    }

    pub fn send(&mut self, messages: &[Message]) {
        let Some(input) = &mut self.input else { return };
        let bytes: Vec<u8> = messages.iter().flat_map(|m| m.bytes()).collect();
        if input.write_all(&bytes).is_err() {
            self.input = None;
        }
    }

    /// Whether the program has ended by itself (quit from its menu, or failed).
    pub fn ended(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)) | Err(_))
    }
}

impl Drop for Doom {
    fn drop(&mut self) {
        // Standard input closed ends the game; it is made sure of after.
        self.input = None;
        for _ in 0..20 {
            if !matches!(self.child.try_wait(), Ok(None)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        unsafe { libc::munmap(self.map as *mut libc::c_void, BYTES) };
        let _ = std::fs::remove_file(&self.frame_file);
    }
}
