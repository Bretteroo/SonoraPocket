// SPDX-License-Identifier: AGPL-3.0-only

//! Which way the sun is from the earth at a moment, for a picture that has
//! the earth in it (Sonora's sunlight.js). It is worked out here, with no
//! network, to about a tenth of a degree.

use crate::glsl::{V3, v3};

/// The direction to the sun from the middle of the earth, one unit long,
/// that many seconds after 1970 began in UTC: how much of it is toward the
/// equator at 90 degrees east, toward the north pole, and toward the equator
/// at Greenwich.
pub fn sunlight(seconds: i64) -> V3 {
    // Since noon UTC on 2000-01-01.
    let days = seconds as f64 / 86_400.0 - 10_957.5;
    let anomaly = (357.5291 + 0.985_600_28 * days).to_radians();
    let ecliptic = (280.4665 + 0.985_647_36 * days + 1.9146 * anomaly.sin() + 0.02 * (2.0 * anomaly).sin()).to_radians();
    let north = 23.4365f64.to_radians().sin() * ecliptic.sin();
    // How far the sun is behind the clock, in days: up to a quarter of an
    // hour either way, by the time of year.
    let late = 0.0053 * anomaly.sin() - 0.0069 * (2.0 * ecliptic).sin();
    let east = -std::f64::consts::TAU * (days - late);
    let level = (1.0 - north * north).sqrt();
    v3((level * east.sin()) as f32, north as f32, (level * east.cos()) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the sun is straight overhead, from the almanac.
    #[test]
    fn the_sun_is_overhead_where_the_almanac_has_it() {
        for (seconds, north, east) in [
            // The equinox, and the two solstices.
            (1_774_017_960, 0.0, -39.6),
            (1_782_030_240, 23.4, 54.5),
            (1_797_886_200, -23.4, -132.9),
            // Noon at Greenwich, with the sun a quarter of an hour behind
            // the clock, and with it as far ahead.
            (1_770_811_200, -13.9, 3.6),
            (1_793_707_200, -15.2, -4.1),
        ] {
            let sun = sunlight(seconds);
            assert!((sun.length() - 1.0).abs() < 1e-6);
            assert!((sun.y.asin().to_degrees() - north).abs() < 0.2, "{seconds}: {} north", sun.y.asin().to_degrees());
            assert!((sun.x.atan2(sun.z).to_degrees() - east).abs() < 0.2, "{seconds}: {} east", sun.x.atan2(sun.z).to_degrees());
        }
    }
}
