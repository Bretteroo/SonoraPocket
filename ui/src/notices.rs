// SPDX-License-Identifier: AGPL-3.0-only

//! The licenses, for the screen: the third-party notices and the app's own
//! license as plain paragraphs, from the two files at the repository's top.

use std::sync::OnceLock;

const NOTICES: &str = include_str!("../../THIRD-PARTY-NOTICES.md");
const LICENSE: &str = include_str!("../../LICENSE");

/// The notices, then the license's whole text, a paragraph a line.
pub fn words() -> &'static str {
    static WORDS: OnceLock<String> = OnceLock::new();
    WORDS.get_or_init(|| format!("{}\n{}", plain(NOTICES), paragraphs(LICENSE)))
}

/// Markdown as plain lines: headings without their marks, a table's rows
/// as "first (second): third", links as their words and address.
fn plain(markdown: &str) -> String {
    let mut out = Vec::new();
    for line in markdown.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(row) = line.strip_prefix('|') {
            let cells: Vec<&str> = row.trim_end_matches('|').split('|').map(str::trim).collect();
            // The heading row and the rule under it say nothing here.
            if cells.iter().all(|c| c.chars().all(|ch| ch == '-')) || cells.first() == Some(&"Crate") {
                continue;
            }
            out.push(match cells.as_slice() {
                [name, used, license] => format!("{name} ({used}): {license}"),
                _ => cells.join(", "),
            });
        } else {
            out.push(inline(line.trim_start_matches('#').trim()));
        }
    }
    out.join("\n")
}

/// A line without code marks, its links written out.
fn inline(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        let Some(mid) = rest[open..].find("](").map(|i| open + i) else { break };
        let Some(close) = rest[mid..].find(')').map(|i| mid + i) else { break };
        out.push_str(&rest[..open]);
        out.push_str(&format!("{} ({})", &rest[open + 1..mid], &rest[mid + 2..close]));
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out.replace('`', "")
}

/// Text broken by hand at a fixed width, as paragraphs of one line each.
fn paragraphs(text: &str) -> String {
    text.split("\n\n").map(|p| p.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|p| !p.is_empty()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notices_read_as_plain_lines_and_the_license_follows() {
        assert_eq!(plain("## Fonts\n\n| Crate | Used by | License |\n|---|---|---|\n| ring | update | Apache-2.0 AND ISC |\nSee [SoCo](https://example.com/soco) and `Cargo.lock`."), "Fonts\nring (update): Apache-2.0 AND ISC\nSee SoCo (https://example.com/soco) and Cargo.lock.");
        assert_eq!(paragraphs("one\ntwo\n\n  three\n"), "one two\nthree");
        let words = words();
        assert!(words.starts_with("Third-party notices\n"));
        assert!(words.contains("GNU AFFERO GENERAL PUBLIC LICENSE") && !words.contains('`') && !words.contains("|---"));
    }
}
