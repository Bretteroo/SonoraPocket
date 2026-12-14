// SPDX-License-Identifier: AGPL-3.0-only

//! The interface's words. The table is generated at build time from the
//! pinned Sonora catalogs; see `build.rs` and `strings/keys.txt`.

include!(concat!(env!("OUT_DIR"), "/strings.rs"));

/// The text for `key` in the locale at `locale` in `LOCALES`.
pub fn text(locale: usize, key: Key) -> &'static str {
    TEXT[locale.min(LOCALES.len() - 1)][key as usize]
}

/// Replace `{name}` placeholders with their values.
/// A number with at most one decimal, written as `locale` writes it.
pub fn decimal(value: f32, locale: usize) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    let text = if rounded.fract() == 0.0 { format!("{}", rounded as i64) } else { format!("{rounded:.1}") };
    let tag = LOCALES[locale.min(LOCALES.len() - 1)];
    let point = ["en-", "ja-", "ko-", "zh-"].iter().any(|p| tag.starts_with(p));
    if point { text } else { text.replace('.', ",") }
}

pub fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = template.to_owned();
    for (name, value) in values {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

/// The index of a locale tag, or of the reference if it is not known.
pub fn locale_index(tag: &str) -> usize {
    LOCALES.iter().position(|t| *t == tag).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reference_is_first_and_reads_as_english() {
        assert_eq!(LOCALES[0], "en-US");
        assert_eq!(text(0, Key::Rooms), "Rooms");
        assert_eq!(text(0, Key::Volume), "Volume");
    }

    #[test]
    fn every_locale_has_every_string() {
        for locale in 0..LOCALES.len() {
            assert!(!text(locale, Key::NowPlaying).is_empty());
        }
        let german = locale_index("de-DE");
        assert_ne!(german, 0);
        assert_ne!(text(german, Key::Settings), text(0, Key::Settings));
    }

    #[test]
    fn placeholders_fill() {
        assert_eq!(fill(text(0, Key::RoomAndCount), &[("room", "Den"), ("count", "2")]), "Den + 2");
    }
}
