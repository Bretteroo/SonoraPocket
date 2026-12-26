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
    quiet: bool,
}

/// A frame that was drawn, or nothing where its picture failed, and whose.
type Done = (u64, Option<Image>);

pub struct Worker {
    jobs: Sender<Job>,
    done: Receiver<Done>,
    /// Frames offered and not yet taken back.
    waiting: usize,
    /// One a test has waited for.
    #[cfg(test)]
    ready: Option<Done>,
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
                    let image = job.engine.try_render_on(job.w, job.h, job.quiet, threads);
                    if outbox.send((job.generation, image)).is_err() {
                        return;
                    }
                }
            })
            .expect("a thread for the moving picture");
        Worker {
            jobs,
            done,
            waiting: 0,
            #[cfg(test)]
            ready: None,
        }
    }

    /// Whether it has all it can take: a frame being drawn and the next
    /// one waiting, so it goes from one to the next without waiting on
    /// the tick.
    pub fn busy(&self) -> bool {
        self.waiting >= 2
    }

    /// Whether a frame is still to come.
    pub fn awaited(&self) -> bool {
        self.waiting > 0
    }

    /// Draw the picture as it stands now, unless it has all it can take.
    pub fn offer(&mut self, generation: u64, engine: &Engine, w: u32, h: u32, quiet: bool) {
        if self.busy() {
            return;
        }
        let job = Job { generation, engine: Box::new(engine.clone()), w, h, quiet };
        if self.jobs.send(job).is_ok() {
            self.waiting += 1;
        }
    }

    /// The frame just finished, with the generation it was drawn for. (Of one
    /// that failed there is nothing, and the one before it stays.)
    pub fn take(&mut self) -> Option<(u64, Image)> {
        #[cfg(test)]
        if let Some((generation, image)) = self.ready.take() {
            self.waiting -= 1;
            return image.map(|image| (generation, image));
        }
        match self.done.try_recv() {
            Ok((generation, image)) => {
                self.waiting = self.waiting.saturating_sub(1);
                image.map(|image| (generation, image))
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.waiting = 0;
                None
            }
        }
    }

    /// Wait for the frame being drawn, if there is one: a test's time is not
    /// the clock's.
    #[cfg(test)]
    pub fn settle(&mut self) {
        if self.waiting > 0 && self.ready.is_none() {
            self.ready = self.done.recv().ok();
        }
    }
}
