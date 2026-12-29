// SPDX-License-Identifier: AGPL-3.0-only

//! Decoded pictures (cover art), held by id so draw lists stay small.

use std::collections::{HashMap, HashSet};

use crate::color::Color;

pub type ImageId = u64;

/// How far a picture that was named has come.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Arrival {
    Here(ImageId),
    #[default]
    Coming,
    /// It would not come. It may be asked for again meanwhile.
    Failed,
}

impl Arrival {
    pub fn here(self) -> Option<ImageId> {
        match self {
            Arrival::Here(id) => Some(id),
            _ => None,
        }
    }
}

/// A cover as it is drawn, which fails where there is none.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cover {
    pub now: Arrival,
    /// The one before it, over it, with how much of that still shows.
    pub before: Option<(Arrival, f32)>,
}

/// Pixels, four bytes each: red, green, blue, and how opaque (not
/// multiplied in).
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

impl Image {
    /// A square picture of a shape in one color, from how much of each of its
    /// pixels the shape covers. What the color comes to is worked out once,
    /// since all of them are made again when a style's colors change.
    pub fn of_shape(side: u32, coverage: &[u8], color: Color) -> Image {
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let alpha: [u8; 256] = std::array::from_fn(|a| byte(a as f32 / 255.0 * color.a));
        let mut rgba = [byte(color.r), byte(color.g), byte(color.b), 0].repeat(coverage.len());
        for (px, &a) in rgba.chunks_exact_mut(4).zip(coverage) {
            px[3] = alpha[usize::from(a)];
        }
        Image { w: side, h: side, rgba }
    }
}

#[derive(Default)]
pub struct Images {
    map: HashMap<ImageId, (Image, u64)>,
    /// Counts insertions, so an image put again under its id is known new.
    next: u64,
    /// Those from outside with parts that are clear.
    clear: HashSet<ImageId>,
}

impl Images {
    pub fn insert(&mut self, id: ImageId, image: Image) {
        debug_assert_eq!(image.rgba.len(), (image.w * image.h * 4) as usize);
        self.next += 1;
        self.map.insert(id, (image, self.next));
        self.clear.remove(&id);
    }

    /// Put a picture from outside, which may have parts that are clear.
    pub fn insert_picture(&mut self, id: ImageId, image: Image) {
        let clear = image.rgba.chunks_exact(4).any(|px| px[3] < 255);
        self.insert(id, image);
        if clear {
            self.clear.insert(id);
        }
    }

    /// Whether something has to lie under it.
    pub fn is_clear(&self, id: ImageId) -> bool {
        self.clear.contains(&id)
    }

    pub fn remove(&mut self, id: ImageId) {
        self.map.remove(&id);
        self.clear.remove(&id);
    }

    /// Take an image out, to put it somewhere else.
    pub fn take(&mut self, id: ImageId) -> Option<Image> {
        self.map.remove(&id).map(|e| e.0)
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
