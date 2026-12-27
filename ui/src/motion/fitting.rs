// SPDX-License-Identifier: AGPL-3.0-only

//! Making a style ready to be put on: its pictures decoded, and for one in
//! motion its engine and first frame. That takes a tenth of a second or more
//! on a small player, so where there is a thread for it, it is done there,
//! while the style before it stays on the screen.

use super::{Engine, Want};
use crate::image::{Image, ImageId};
use crate::style::{self, Style};

/// A style to make ready, and what it goes by.
pub struct Fitting {
    pub style: &'static Style,
    /// The day, which a picture's figures go by.
    pub day: String,
    /// The picture before it, whose clock it goes on by.
    pub was: Option<Engine>,
    /// What its first frame shows, where that is to be drawn as well.
    pub scene: Option<Scene>,
}

/// What the screen shows and what plays.
pub struct Scene {
    pub want: Want,
    pub cover: Option<(ImageId, Image)>,
    pub album: String,
    pub room: String,
}

/// A style made ready.
pub struct Fitted {
    pub calm: Option<Image>,
    pub wall: Option<Image>,
    pub home: Option<Image>,
    /// The pane of glass behind a list, for one that has it.
    pub pane: Option<Image>,
    pub motion: Option<Engine>,
    pub first: Option<Image>,
}

impl Fitting {
    /// Make it ready, its first frame shared among `threads` cores.
    pub fn fit(self, threads: usize) -> Fitted {
        // What the style before it kept from frame to frame is not wanted now.
        sonora_motion::let_go();
        let style = self.style;
        let ground = style.ground_bottom.hex();
        let mut motion = style.motion.and_then(|m| Engine::new(m, style.light, ground, &self.day));
        if let (Some(now), Some(was)) = (&mut motion, &self.was) {
            now.go_on_from(was);
        }
        let first = motion.as_mut().zip(self.scene).map(|(engine, scene)| {
            engine.subject(scene.cover.as_ref().map(|(id, image)| (*id, image)), &scene.album, &scene.room);
            engine.step(0.0, &scene.want);
            let (w, h) = engine.size(crate::view::screen_w() as u32, crate::view::screen_h() as u32);
            engine.first(w, h, scene.want.quiet, ground, threads)
        });
        Fitted {
            calm: style.calm.and_then(style::decode),
            wall: style.wall.and_then(style::decode),
            home: style.home.and_then(style::decode),
            pane: (style.glass > 0.0).then(|| crate::drum::pane(style)),
            motion,
            first,
        }
    }
}
