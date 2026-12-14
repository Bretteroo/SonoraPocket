// SPDX-License-Identifier: AGPL-3.0-only

//! Frames of a style in motion drawn away from the tick: a thread of its
//! own takes a copy of the picture as it stands, draws it whole among a
//! few cores, and hands it back. The tick only offers work and takes what
//! is done, so the wheel never waits on a frame, and a slow picture gets
//! all the time the cores have to spare instead of a sliver of each tick.

use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;

use super::Engine;
use crate::image::Image;

/// A frame to draw: whose (the engine's generation), and how.
struct Job {
    generation: u64,
    engine: Box<Engine>,
    w: u32,
    h: u32,
    screen_w: f32,
    screen_h: f32,
    quiet: bool,
}

pub struct Worker {
    jobs: Sender<Job>,
    done: Receiver<(u64, Image)>,
    /// Frames offered and not yet taken back.
    waiting: usize,
}

impl Worker {
    /// A thread that draws each frame among `threads` cores.
    pub fn start(threads: usize) -> Worker {
        let (jobs, inbox) = mpsc::channel::<Job>();
        let (outbox, done) = mpsc::channel();
        thread::Builder::new()
            .name("motion".into())
            .spawn(move || {
                while let Ok(job) = inbox.recv() {
                    let image = job.engine.render_on(job.w, job.h, job.screen_w, job.screen_h, job.quiet, threads);
                    if outbox.send((job.generation, image)).is_err() {
                        return;
                    }
                }
            })
            .expect("a thread for the moving picture");
        Worker { jobs, done, waiting: 0 }
    }

    /// Whether it has all it can take: a frame being drawn and the next
    /// one waiting, so it goes from one to the next without waiting on
    /// the tick.
    pub fn busy(&self) -> bool {
        self.waiting >= 2
    }

    /// Draw the picture as it stands now, unless it has all it can take.
    #[allow(clippy::too_many_arguments)]
    pub fn offer(&mut self, generation: u64, engine: &Engine, w: u32, h: u32, screen_w: f32, screen_h: f32, quiet: bool) {
        if self.busy() {
            return;
        }
        let job = Job { generation, engine: Box::new(engine.clone()), w, h, screen_w, screen_h, quiet };
        if self.jobs.send(job).is_ok() {
            self.waiting += 1;
        }
    }

    /// The frame just finished, with the generation it was drawn for.
    pub fn take(&mut self) -> Option<(u64, Image)> {
        match self.done.try_recv() {
            Ok(done) => {
                self.waiting = self.waiting.saturating_sub(1);
                Some(done)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.waiting = 0;
                None
            }
        }
    }
}
