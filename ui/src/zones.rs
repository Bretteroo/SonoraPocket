// SPDX-License-Identifier: AGPL-3.0-only

//! Time zones: the speakers' own table of them, with Sonora's names for
//! each (read out of its sources when this is built), and the rules for
//! daylight saving time the player needs to keep its clock in a zone
//! chosen by hand.

include!(concat!(env!("OUT_DIR"), "/zones.rs"));

/// "(GMT-08:00)", as Sonora writes an offset.
pub fn offset_label(minutes: i32) -> String {
    format!("(GMT{}{:02}:{:02})", if minutes < 0 { '-' } else { '+' }, minutes.abs() / 60, minutes.abs() % 60)
}

/// A speaker's own zone entry named (Sonora's zoneLabel): by the table's
/// name only where the entry at that index agrees with it, else by its
/// offset alone.
pub fn entry_label(index: usize, offset: i32, dst: bool) -> String {
    match ZONES.get(index) {
        Some((name, minutes, rule)) if *minutes == offset && *rule == dst => format!("{} {name}", offset_label(offset)),
        _ => offset_label(offset),
    }
}

/// "(GMT-08:00) Pacific Time (US & Canada); Tijuana".
pub fn label(index: usize) -> String {
    let (name, minutes, _) = ZONES[index % ZONES.len()];
    format!("{} {name}", offset_label(minutes))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rule {
    None,
    /// The United States and Canada: the second Sunday of March to the
    /// first of November, at 2:00 local time.
    America,
    /// The European Union: the last Sunday of March to the last of
    /// October, at 1:00 UTC.
    Europe,
    /// Southern Australia: the first Sunday of October to the first of
    /// April, at 2:00 standard time.
    Australia,
    /// New Zealand: the last Sunday of September to the first of April.
    Zealand,
    /// Chile: the first Sunday of September to the first of April.
    Chile,
}

fn rule(index: usize) -> Rule {
    let (name, minutes, dst) = ZONES[index % ZONES.len()];
    if !dst || name.contains("Brasilia") || name.contains("Tehran") {
        Rule::None
    } else if name.contains("Santiago") {
        Rule::Chile
    } else if name.contains("Auckland") {
        Rule::Zealand
    } else if minutes >= 570 {
        Rule::Australia
    } else if minutes <= -180 && !name.contains("Greenland") {
        Rule::America
    } else {
        Rule::Europe
    }
}

/// Days since 1970-01-01 of a date.
pub(crate) fn days(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The year of a day since 1970-01-01.
fn year_of(day: i64) -> i64 {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    yoe + era * 400 + if month <= 2 { 1 } else { 0 }
}

/// The day of the `nth` Sunday of a month (1 the first; 0 the last).
fn sunday(year: i64, month: i64, nth: i64) -> i64 {
    // 1970-01-01 was a Thursday: day 3 is the first Sunday.
    let next_sunday = |day: i64| day + (3 - day).rem_euclid(7);
    if nth == 0 {
        let first_of_next = if month == 12 { days(year + 1, 1, 1) } else { days(year, month + 1, 1) };
        next_sunday(first_of_next - 7)
    } else {
        next_sunday(days(year, month, 1)) + 7 * (nth - 1)
    }
}

/// The date (year, month, day) of a moment, seconds since 1970.
pub fn date_of(t: i64) -> (i64, i64, i64) {
    let z = t.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + if month <= 2 { 1 } else { 0 }, month, day)
}

/// The offset from UTC, in minutes, in a zone at `now` (seconds since
/// 1970, UTC).
pub fn offset_at(index: usize, now: i64) -> i32 {
    let (_, standard, _) = ZONES[index % ZONES.len()];
    let std_s = standard as i64 * 60;
    let year = year_of((now + std_s).div_euclid(86_400));
    // A moment given as a day and local standard hours, in UTC.
    let at = |day: i64, hours: i64| day * 86_400 + hours * 3600 - std_s;
    let summer = match rule(index) {
        Rule::None => false,
        Rule::America => now >= at(sunday(year, 3, 2), 2) && now < at(sunday(year, 11, 1), 1),
        Rule::Europe => now >= sunday(year, 3, 0) * 86_400 + 3600 && now < sunday(year, 10, 0) * 86_400 + 3600,
        Rule::Australia => now < at(sunday(year, 4, 1), 2) || now >= at(sunday(year, 10, 1), 2),
        Rule::Zealand => now < at(sunday(year, 4, 1), 2) || now >= at(sunday(year, 9, 0), 2),
        Rule::Chile => now < at(sunday(year, 4, 1), 0) || now >= at(sunday(year, 9, 1), 0),
    };
    standard + if summer { 60 } else { 0 }
}

/// The offset from UTC a speaker keeps, from its local time
/// ("2026-07-01 09:30:00") and the UTC time it was read at, to the
/// nearest quarter hour.
pub fn offset_from_local(local: &str, now: i64) -> Option<i32> {
    let (date, time) = local.trim().split_once(' ')?;
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, mo, da) = (d.next()??, d.next()??, d.next()??);
    let mut t = time.split(':').map(|p| p.parse::<i64>().ok());
    let (h, mi, s) = (t.next()??, t.next()??, t.next().flatten().unwrap_or(0));
    let local = days(y, mo, da) * 86_400 + h * 3600 + mi * 60 + s;
    let minutes = ((local - now) as f64 / 900.0).round() as i32 * 15;
    (-720..=840).contains(&minutes).then_some(minutes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(name: &str) -> usize {
        ZONES.iter().position(|z| z.0.contains(name)).unwrap()
    }

    #[test]
    fn the_table_is_sonoras_and_named_as_sonora_names_it() {
        assert_eq!(ZONES.len(), 75);
        assert_eq!(label(find("Pacific Time")), "(GMT-08:00) Pacific Time (US & Canada); Tijuana");
        assert_eq!(label(find("Kathmandu")), "(GMT+05:45) Kathmandu");
    }

    #[test]
    fn summer_time_comes_and_goes_by_each_rule() {
        let utc = |y: i64, m: i64, d: i64, h: i64| days(y, m, d) * 86_400 + h * 3600;
        let pacific = find("Pacific Time");
        assert_eq!(offset_at(pacific, utc(2026, 1, 15, 12)), -480);
        assert_eq!(offset_at(pacific, utc(2026, 7, 1, 12)), -420);
        // 2026-03-08 is the second Sunday of March: 2:00 PST is 10:00 UTC.
        assert_eq!(offset_at(pacific, utc(2026, 3, 8, 9)), -480);
        assert_eq!(offset_at(pacific, utc(2026, 3, 8, 11)), -420);
        let london = find("London");
        assert_eq!(offset_at(london, utc(2026, 3, 29, 0)), 0);
        assert_eq!(offset_at(london, utc(2026, 3, 29, 2)), 60);
        assert_eq!(offset_at(london, utc(2026, 10, 25, 2)), 0);
        let sydney = find("Sydney");
        assert_eq!(offset_at(sydney, utc(2026, 1, 15, 0)), 660);
        assert_eq!(offset_at(sydney, utc(2026, 7, 1, 0)), 600);
        assert_eq!(offset_at(find("Arizona"), utc(2026, 7, 1, 0)), -420);
        assert_eq!(offset_at(find("Brasilia"), utc(2026, 1, 1, 0)), -180);
    }

    #[test]
    fn a_speakers_local_time_gives_its_offset() {
        let now = days(2026, 7, 1) * 86_400 + 16 * 3600 + 30 * 60 + 7;
        assert_eq!(offset_from_local("2026-07-01 09:30:05", now), Some(-420));
        assert_eq!(offset_from_local("2026-07-01 22:15:00", now), Some(345));
        assert_eq!(offset_from_local("nonsense", now), None);
    }
}
