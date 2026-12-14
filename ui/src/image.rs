// SPDX-License-Identifier: AGPL-3.0-only

//! Decoded pictures (cover art), held by id so draw lists stay small.

use std::collections::HashMap;

pub type ImageId = u64;

/// Pixels, four bytes each: red, green, blue, and how opaque (not
/// multiplied in). Pictures from outside are opaque; the screen coming on
/// draws with some that are not.
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

#[derive(Default)]
pub struct Images {
    map: HashMap<ImageId, (Image, u64)>,
    /// Counts insertions, so an image put again under its id is known new.
    next: u64,
}

impl Images {
    pub fn insert(&mut self, id: ImageId, image: Image) {
        debug_assert_eq!(image.rgba.len(), (image.w * image.h * 4) as usize);
        self.next += 1;
        self.map.insert(id, (image, self.next));
    }

    pub fn remove(&mut self, id: ImageId) {
        self.map.remove(&id);
    }

    pub fn get(&self, id: ImageId) -> Option<&Image> {
        self.map.get(&id).map(|e| &e.0)
    }

    /// Which putting of the image this is: it changes whenever the image
    /// under `id` is put again.
    pub fn generation(&self, id: ImageId) -> Option<u64> {
        self.map.get(&id).map(|e| e.1)
    }

    pub fn contains(&self, id: ImageId) -> bool {
        self.map.contains_key(&id)
    }

    pub fn ids(&self) -> impl Iterator<Item = ImageId> + '_ {
        self.map.keys().copied()
    }
}
