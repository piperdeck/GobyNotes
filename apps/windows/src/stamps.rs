//! Dates: how notes write them, how a date stamp shows, and how one's written for other apps (specs/features/date-stamps.md).
use crate::prefs;
use goby_core::note::Note;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::System::Time::*;
use windows::core::*;

fn utc(iso: &str) -> Option<SYSTEMTIME> {
    let part = |r: std::ops::Range<usize>| iso.get(r)?.parse::<u16>().ok();
    Some(SYSTEMTIME { wYear: part(0..4)?, wMonth: part(5..7)?, wDay: part(8..10)?, wHour: part(11..13)?, wMinute: part(14..16)?, wSecond: part(17..19).unwrap_or(0), ..Default::default() })
}
/// In the person's own time zone, as it was then.
fn local(utc: &SYSTEMTIME) -> Option<SYSTEMTIME> {
    let mut local = SYSTEMTIME::default();
    unsafe { SystemTimeToTzSpecificLocalTime(None, utc, &mut local).ok()?; }
    Some(local)
}
/// In tenths of a microsecond.
fn ticks(t: &SYSTEMTIME) -> Option<i64> {
    let mut f = FILETIME::default();
    unsafe { SystemTimeToFileTime(t, &mut f).ok()?; }
    Some((f.dwHighDateTime as i64) << 32 | f.dwLowDateTime as i64)
}
/// Now, as notes write dates.
pub fn now() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetSystemTime() };
    iso(&t)
}
fn iso(t: &SYSTEMTIME) -> String { format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond) }
/// Days from one date to another.
pub fn days(from: &str, to: &str) -> Option<f64> { Some((ticks(&utc(to)?)? - ticks(&utc(from)?)?) as f64 / 864e9) }

fn date(t: &SYSTEMTIME, flags: ENUM_DATE_FORMATS_FLAGS, pattern: Option<&str>, locale: PCWSTR) -> String {
    let (mut text, pattern) = ([0u16; 120], pattern.map(HSTRING::from));
    let n = unsafe { GetDateFormatEx(locale, flags, Some(t), pattern.as_ref().map_or(PCWSTR::null(), |p| PCWSTR(p.as_ptr())), Some(&mut text), PCWSTR::null()) };
    String::from_utf16_lossy(&text[..(n - 1).max(0) as usize])
}
fn time(t: &SYSTEMTIME) -> String {
    let mut text = [0u16; 80];
    let n = unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(t), PCWSTR::null(), Some(&mut text)) };
    // (Never the narrow spaces some languages put before AM and PM.)
    String::from_utf16_lossy(&text[..(n - 1).max(0) as usize]).replace(['\u{202F}', '\u{A0}'], " ")
}

/// A stamp's UTC date in the person's own time zone and format, as its chip shows it.
pub fn stamp(iso: &str, day_only: bool) -> Option<String> {
    let t = local(&utc(iso)?)?;
    let day = date(&t, DATE_SHORTDATE, None, PCWSTR::null());
    Some(if day_only { day } else { format!("{day} {}", time(&t)) })
}

/// A stamp as other apps get it, without its brackets, in the format chosen in Settings.
pub fn written(s: &Note) -> String {
    let get = |key: &str| s.get(key).and_then(|v| v.as_str()).unwrap_or("");
    write(get("date"), get("kind") == "today", &prefs::text("stampFormat")).unwrap_or_else(|| get("date").into())
}
/// In one of format/Settings.md's formats.
pub fn write(iso: &str, day_only: bool, format: &str) -> Option<String> {
    let utc = utc(iso)?;
    let t = local(&utc)?;
    let system = |day: String| if day_only { day } else { format!("{day} {}", time(&t)) };
    let with = |day: &str, both: &str| pattern(&t, &utc, if day_only { day } else { both }, w!("en-US"));
    match format {
        "isoWeekday" => with("yyyy-MM-dd EEE", "yyyy-MM-dd EEE HH:mm"),
        "rfc3339" => with("yyyy-MM-dd", "yyyy-MM-dd'T'HH:mm:ssXXX"),
        "short" => Some(system(date(&t, DATE_SHORTDATE, None, PCWSTR::null()))),
        // (Windows has no medium one: the long one, without the weekday and with short months.)
        "medium" => {
            let mut long = [0u16; 80];
            let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_SLONGDATE, Some(&mut long)) };
            let long = String::from_utf16_lossy(&long[..(n - 1).max(0) as usize]).replace("dddd", "").replace("MMMM", "MMM");
            Some(system(date(&t, ENUM_DATE_FORMATS_FLAGS(0), Some(long.trim_matches([' ', ','])), PCWSTR::null())))
        }
        "long" => Some(system(date(&t, DATE_LONGDATE, None, PCWSTR::null()))),
        "custom" => {
            let chosen = prefs::text(if day_only { "stampCustomDate" } else { "stampCustomDateTime" });
            pattern(&t, &utc, if !chosen.is_empty() { &chosen } else if day_only { "yyyy-MM-dd" } else { "yyyy-MM-dd HH:mm" }, PCWSTR::null())
        }
        _ => with("yyyy-MM-dd", "yyyy-MM-dd HH:mm"),
    }
}

/// A Unicode date pattern's usual fields; a letter it doesn't know is left out.
fn pattern(t: &SYSTEMTIME, utc: &SYSTEMTIME, pattern: &str, locale: PCWSTR) -> Option<String> {
    let offset = (ticks(t)? - ticks(utc)?) / 600_000_000;
    let named = |p: &str| date(t, ENUM_DATE_FORMATS_FLAGS(0), Some(p), locale);
    let mut out = String::new();
    let mut rest = pattern.chars().peekable();
    while let Some(c) = rest.next() {
        if c == '\'' {
            if rest.next_if_eq(&'\'').is_some() { out.push('\''); continue; }
            while let Some(c) = rest.next() { if c != '\'' { out.push(c); } else if rest.next_if_eq(&'\'').is_some() { out.push('\''); } else { break; } }
            continue;
        }
        if !c.is_ascii_alphabetic() { out.push(c); continue; }
        let mut n = 1;
        while rest.next_if_eq(&c).is_some() { n += 1; }
        let number = |v: u16| format!("{v:0n$}");
        let twelve = if t.wHour % 12 == 0 { 12 } else { t.wHour % 12 };
        out.push_str(&match (c, n) {
            ('y' | 'u', 2) => format!("{:02}", t.wYear % 100),
            ('y' | 'u', _) => number(t.wYear),
            ('M' | 'L', 1 | 2) => number(t.wMonth),
            ('M' | 'L', 3) => named("MMM"), ('M' | 'L', _) => named("MMMM"),
            ('d', _) => number(t.wDay),
            ('E', 1..=3) => named("ddd"), ('E', _) => named("dddd"),
            ('H', _) => number(t.wHour), ('h', _) => number(twelve), ('m', _) => number(t.wMinute), ('s', _) => number(t.wSecond),
            ('a', _) => (if t.wHour < 12 { "AM" } else { "PM" }).into(),
            ('X', _) if offset == 0 => "Z".into(),
            ('X' | 'x' | 'Z', _) => {
                let (sign, by) = (if offset < 0 { '-' } else { '+' }, offset.abs());
                let colon = if c == 'Z' && n < 5 || n == 2 { "" } else { ":" };
                if n == 1 && c != 'Z' { format!("{sign}{:02}", by / 60) } else { format!("{sign}{:02}{colon}{:02}", by / 60, by % 60) }
            }
            _ => String::new(),
        });
    }
    Some(out)
}
