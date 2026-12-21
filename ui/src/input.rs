// SPDX-License-Identifier: AGPL-3.0-only

/// Everything the player's controls can say. The wheel sends one step per
/// detent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    WheelClockwise,
    WheelCounterclockwise,
    Select,
    /// Select held down.
    Menu,
    Back,
    /// Back held down.
    Home,
    PlayPause,
    /// Play/Pause held down: CR300's Mute key held, which mutes every room.
    PlayPauseHeld,
    Next,
    Previous,
    VolumeUp,
    VolumeDown,
    Power,
    /// The power key held down.
    PowerHeld,
    /// A key down or up, while a game has the keys.
    Pad(crate::doom::Pad, bool),
}
