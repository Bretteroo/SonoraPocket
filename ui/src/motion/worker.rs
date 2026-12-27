// SPDX-License-Identifier: AGPL-3.0-only

//! Frames of a style in motion drawn away from the tick: a thread of its
//! own takes a copy of the picture as it stands, draws it whole among a
//! few cores, and hands it back. The tick only offers work and takes what
//! is done, so the wheel never waits on a frame, and a slow picture gets
//! all the time the cores have to spare instead of a sliver of each tick.
//! A style about to be put on is made ready there too.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread;

use super::fitting::{Fitted, Fitting};
use super::Engine;
use crate::image::Image;

/// What there is to do.
enum Job {
    /// A frame of the picture as it stands: `w` by `h`, on a page of words
    /// or not, and what goes with it.
    Frame { engine: Box<Engine>, w: u32, h: u32, quiet: bool, of: Of },
    /// A style to make ready.
    Fit(Box<Fitting>),
}

/// How long after the one before it, in seconds, a frame shows the picture, and
/// which page it is for: they are counted, where another has the picture
/// otherwise.
#[derive(Clone, Copy, PartialEq)]
pub struct Of {
    pub after: f32,
    pub page: u64,
}

/// What was done.
pub enum Done {
    Frame(Image, Of),
    Fitted(Box<Fitted>),
}

pub struct Worker {
    /// Each with whom it is for (the engine's generation).
    jobs: Sender<(u64, Job)>,
    /// Nothing where the picture failed, or was not wanted any more.
    done: Receiver<(u64, Option<Done>)>,
    /// Jobs given and not yet taken back.
    waiting: usize,
    /// The newest engine there was a job for: what is still to be done for
    /// one before it is not wanted any more.
    newest: Arc<AtomicU64>,
    /// What a test has waited for (`settle`).
    #[cfg(test)]
    ready: Option<(u64, Option<Done>)>,
}

impl Worker {
    /// A thread that draws each frame among `threads` cores.
    pub fn start(threads: usize) -> Worker {
        let (jobs, inbox) = mpsc::channel::<(u64, Job)>();
        let (outbox, done) = mpsc::channel();
        let newest = Arc::new(AtomicU64::new(0));
        let wanted = newest.clone();
        thread::Builder::new()
            .name("motion".into())
            .spawn(move || {
                while let Ok((generation, job)) = inbox.recv() {
                    let done = match job {
                        _ if generation < wanted.load(Ordering::Relaxed) => None,
                        Job::Frame { engine, w, h, quiet, of } => engine.try_render_on(w, h, quiet, threads).map(|image| Done::Frame(image, of)),
                        Job::Fit(fitting) => Some(Done::Fitted(Box::new(fitting.fit(threads)))),
                    };
                    if outbox.send((generation, done)).is_err() {
                        return;
                    }
                }
            })
            .expect("a thread for the moving picture");
        Worker {
            jobs,
            done,
            waiting: 0,
            newest,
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

    /// Whether something is still to come.
    pub fn awaited(&self) -> bool {
        self.waiting > 0
    }

    /// Draw the picture as it stands now, unless it has all it can take.
    pub fn offer(&mut self, generation: u64, engine: &Engine, w: u32, h: u32, quiet: bool, of: Of) {
        if !self.busy() {
            self.send(generation, Job::Frame { engine: Box::new(engine.clone()), w, h, quiet, of });
        }
    }

    /// Make a style ready, next after what is being done now.
    pub fn fit(&mut self, generation: u64, fitting: Fitting) {
        self.send(generation, Job::Fit(Box::new(fitting)));
    }

    fn send(&mut self, generation: u64, job: Job) {
        self.newest.store(generation, Ordering::Relaxed);
        if self.jobs.send((generation, job)).is_ok() {
            self.waiting += 1;
        }
    }

    /// What was finished last, with the generation it was done for. (What
    /// failed, or was not wanted any more, is passed over.)
    pub fn take(&mut self) -> Option<(u64, Done)> {
        loop {
            // In a test it is done when the test has waited for it.
            #[cfg(test)]
            let done = self.ready.take().ok_or(TryRecvError::Empty);
            #[cfg(not(test))]
            let done = self.done.try_recv();
            match done {
                Ok((generation, done)) => {
                    self.waiting = self.waiting.saturating_sub(1);
                    if let Some(done) = done {
                        return Some((generation, done));
                    }
                }
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    self.waiting = 0;
                    return None;
                }
            }
        }
    }

    /// Wait for what is being done, if there is anything: a test's time is
    /// not the clock's.
    #[cfg(test)]
    pub fn settle(&mut self) {
        if self.waiting > 0 && self.ready.is_none() {
            self.ready = self.done.recv().ok();
        }
    }
}
