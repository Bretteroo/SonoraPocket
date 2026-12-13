// SPDX-License-Identifier: AGPL-3.0-only

//! Decoded pictures (cover art), held by id so draw lists stay small.

use std::collections::HashMap;

pub type ImageId = u64;

/// Opaque pixels, four bytes each: red, green, blue, and an unused 255.
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

#[derive(Default)]
pub struct Images {
    map: HashMap<ImageId, Image>,
}

impl Images {
    pub fn insert(&mut self, id: ImageId, image: Image) {
        debug_assert_eq!(image.rgba.len(), (image.w * image.h * 4) as usize);
        self.map.insert(id, image);
    }

    pub fn remove(&mut self, id: ImageId) {
        self.map.remove(&id);
    }

    pub fn get(&self, id: ImageId) -> Option<&Image> {
        self.map.get(&id)
    }

    pub fn contains(&self, id: ImageId) -> bool {
        self.map.contains_key(&id)
    }

    pub fn ids(&self) -> impl Iterator<Item = ImageId> + '_ {
        self.map.keys().copied()
    }
}
