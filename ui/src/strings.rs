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

    /// Sonora's words for the page it is in, or for the server behind it,
    /// are wrong here: the player has neither. The one left speaks of the
    /// browser somebody signs in with, on a phone or a computer.
    #[test]
    fn the_player_is_never_called_a_browser_or_a_server() {
        const BROWSER: [&str; 15] = ["browser", "navigateur", "navegador", "selain", "selaim", "böngésző", "prohlížeč", "przeglądark", "браузер", "nettleser", "webbläsare", "ブラウザ", "브라우저", "浏览器", "瀏覽器"];
        const SERVER: [&str; 19] = ["sonora server", "sonora-server", "servidor sonora", "servidor de sonora", "servidor do sonora", "serveur sonora", "server sonora", "serveru sonora", "serwer sonora", "serwera sonora", "сервер sonora", "сервера sonora", "sonora-palvel", "sonora szerver", "sonora-kiszolgáló", "sonora サーバー", "sonora 서버", "sonora 服务器", "sonora 伺服器"];
        let named: Vec<&str> = include_str!("../strings/keys.txt").lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(|l| l.split_once('=').unwrap().0.trim()).collect();
        assert_eq!(named.len(), TEXT[0].len());
        let mut found = Vec::new();
        for (locale, tag) in LOCALES.iter().enumerate() {
            for (name, text) in named.iter().zip(TEXT[locale]) {
                let text = text.to_lowercase();
                if (*name != "OtherAccount" && BROWSER.iter().any(|w| text.contains(w))) || SERVER.iter().any(|w| text.contains(w)) {
                    found.push(format!("{tag} {name}"));
                }
            }
        }
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn placeholders_fill() {
        assert_eq!(fill(text(0, Key::RoomAndCount), &[("room", "Den"), ("count", "2")]), "Den + 2");
    }
}
