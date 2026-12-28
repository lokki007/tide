//! The calendar: days counted from 1970 and their names.
pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// Year, month and day of a number of days since 1970.
pub fn ymd(n: i64) -> (i64, u32, u32) {
    let z = n + 719_468;
    let (era, d) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let y = (d - d / 1460 + d / 36_524 - d / 146_096) / 365;
    let doy = d - (365 * y + y / 4 - y / 100);
    // Months counted from March, so that the odd day comes last.
    let m = (5 * doy + 2) / 153;
    (y + era * 400 + (m >= 10) as i64, (if m < 10 { m + 3 } else { m - 9 }) as u32, (doy - (153 * m + 2) / 5 + 1) as u32)
}
/// Days from 1970 to this one.
pub fn days(y: i64, m: u32, d: u32) -> i64 {
    let (y, m, d) = (y - (m <= 2) as i64, m as i64, d as i64);
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
/// How many days a month has.
pub fn long(y: i64, m: u32) -> u32 { match m { 2 => 28 + (y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)) as u32, 4 | 6 | 9 | 11 => 30, _ => 31 } }

#[cfg(test)]
mod tests {
    use super::*;
    /// Every day from 1600 to 2500, gone through one after another as on a paper calendar.
    #[test]
    fn day_after_day() {
        let mut n = -135_140;
        for y in 1600..2500 { for m in 1..=12 { for d in 1..=long(y, m) { assert_eq!((ymd(n), days(y, m, d)), ((y, m, d), n)); n += 1; } } }
        for (y, m, d, n) in [(1970, 1, 1, 0), (1969, 12, 31, -1), (2000, 2, 29, 11_016), (1900, 3, 1, -25_508), (2100, 3, 1, 47_541), (9999, 12, 31, 2_932_896)] { assert_eq!((days(y, m, d), ymd(n)), (n, (y, m, d))); }
        assert_eq!((long(1900, 2), long(2000, 2), long(2024, 2), long(2100, 2)), (28, 29, 29, 28));
    }
}
