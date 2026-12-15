// SPDX-License-Identifier: AGPL-3.0-only
//! The flags CR300 shows on the page that chooses a language, drawn at
//! build time from its flags.jsx (build_styles.rs).

use crate::image::{Image, ImageId, Images};

include!(concat!(env!("OUT_DIR"), "/flags.rs"));

const ID: ImageId = 0x464c_4147_0000_0000;

/// The image of a locale's flag, once `load` has put them in.
pub fn id(tag: &str) -> Option<ImageId> {
    FLAGS.iter().position(|(t, _)| *t == tag).map(|i| ID + i as ImageId)
}

/// Put every flag in the images, once.
pub fn load(images: &mut Images) {
    if FLAGS.is_empty() || images.contains(ID) {
        return;
    }
    for (i, (_, rgba)) in FLAGS.iter().enumerate() {
        images.insert(ID + i as ImageId, Image { w: W, h: H, rgba: rgba.to_vec() });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_locale_has_its_flag() {
        for tag in crate::strings::LOCALES {
            assert!(super::id(tag).is_some(), "{tag} has no flag");
        }
        for (tag, rgba) in super::FLAGS {
            assert_eq!(rgba.len(), (super::W * super::H * 4) as usize, "{tag}");
            assert!(rgba.chunks(4).any(|p| p[3] == 255), "{tag} draws nothing");
        }
    }
}
