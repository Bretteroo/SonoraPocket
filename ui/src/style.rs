// SPDX-License-Identifier: AGPL-3.0-only

//! Styles: the ground, the ink, one accent, and an optional moving picture.

use crate::color::Color;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
    None,
    /// Out-of-focus city lights drifting across the screen.
    CityLights,
}

#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub name: &'static str,
    /// The ground runs from `ground_top` to `ground_bottom`.
    pub ground_top: Color,
    pub ground_bottom: Color,
    pub ink: Color,
    pub accent: Color,
    pub picture: Picture,
    /// Styles with a picture set the focused row on a pane of darker glass,
    /// so text stays readable over whatever moves behind it.
    pub pane: bool,
}

pub const BASIC_BLACK: Style = Style {
    name: "Basic Black",
    ground_top: Color::BLACK,
    ground_bottom: Color::BLACK,
    ink: Color::WHITE,
    accent: Color::rgb(0xffb86b),
    picture: Picture::None,
    pane: false,
};

pub const CITY_LIGHTS: Style = Style {
    name: "City Lights",
    ground_top: Color::rgb(0x04050f),
    ground_bottom: Color::rgb(0x141024),
    ink: Color::rgb(0xfff4e8),
    accent: Color::rgb(0xffb86a),
    picture: Picture::CityLights,
    pane: true,
};

pub const ALL: [Style; 2] = [BASIC_BLACK, CITY_LIGHTS];
