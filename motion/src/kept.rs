// SPDX-License-Identifier: AGPL-3.0-only

//! Letting go of what a picture keeps from one frame to the next, when
//! another is shown: it can be a few megabytes, and there are many pictures.

use std::sync::{Arc, Mutex, PoisonError};

/// Something that keeps what a picture has worked out.
pub(crate) trait Keeps: Sync {
    fn let_go(&self);
}

impl<T: Default + Send> Keeps for Mutex<T> {
    fn let_go(&self) {
        *self.lock().unwrap_or_else(PoisonError::into_inner) = T::default();
    }
}

static KEEPING: Mutex<Vec<&'static dyn Keeps>> = Mutex::new(Vec::new());

/// Say of one, which was empty, that there is something in it now.
pub(crate) fn keeping(one: &'static dyn Keeps) {
    KEEPING.lock().unwrap_or_else(PoisonError::into_inner).push(one);
}

/// Let go of all that pictures keep. What is wanted again is worked out
/// again, so this is for when another style is chosen.
pub fn let_go() {
    // (A frame may be under way that asks for one of them meanwhile.)
    let all = std::mem::take(&mut *KEEPING.lock().unwrap_or_else(PoisonError::into_inner));
    for one in all {
        one.let_go();
    }
}

/// One thing worked out, and kept for as long as what it was worked out for
/// is the same.
pub struct Once<K, T>(Mutex<Option<(K, Arc<T>)>>);

impl<K: Send, T: Send + Sync> Keeps for Once<K, T> {
    fn let_go(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

impl<K: PartialEq + Send, T: Send + Sync> Once<K, T> {
    pub const fn new() -> Once<K, T> {
        Once(Mutex::new(None))
    }

    pub fn get(&'static self, key: K, of: impl FnOnce() -> T) -> Arc<T> {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, kept)) = kept.as_ref().filter(|(was, _)| *was == key) {
            return kept.clone();
        }
        let new = Arc::new(of());
        if kept.replace((key, new.clone())).is_none() {
            keeping(self);
        }
        new
    }
}

/// Work out something in many pieces, shared among the cores: a first frame
/// has to wait for all that is kept.
pub fn shared<T: Send>(pieces: impl Iterator<Item = T>, of: impl Fn(T) + Sync) {
    let pieces = Mutex::new(pieces.collect::<Vec<T>>());
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(1, |n| n.get().min(4)) {
            scope.spawn(|| {
                loop {
                    let Some(piece) = pieces.lock().unwrap_or_else(PoisonError::into_inner).pop() else { break };
                    of(piece);
                }
            });
        }
    });
}
