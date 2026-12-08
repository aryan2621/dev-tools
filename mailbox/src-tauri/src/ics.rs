use serde::Serialize;

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    pub uid: String,
    pub summary: String,
    pub start: String,
    pub start_ms: Option<i64>,
    pub end: String,
    pub organizer: String,
    pub sequence: i64,
}

fn unfold(s: &str) -> Vec<String> {
    let mut lines: Vec<String> = vec![];
    for l in s.lines() {
        match (l.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(rest), Some(prev)) => prev.push_str(rest),
            _ => lines.push(l.to_string()),
        }
    }
    lines
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

fn utc_ms(v: &str) -> Option<i64> {
    let v = v.strip_suffix('Z')?;
    let n = |r: std::ops::Range<usize>| v.get(r)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, s) = (n(0..4)?, n(4..6)?, n(6..8)?, n(9..11)?, n(11..13)?, n(13..15)?);
    Some(((days_from_civil(y, mo, d) * 24 + h) * 60 + mi) * 60_000 + s * 1000)
}

fn stamp(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let secs = ms.div_euclid(1000).rem_euclid(86_400);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z", secs / 3600, secs / 60 % 60, secs % 60)
}

pub fn parse(src: &str) -> Option<Invite> {
    let mut inv = Invite {
        uid: String::new(),
        summary: String::new(),
        start: String::new(),
        start_ms: None,
        end: String::new(),
        organizer: String::new(),
        sequence: 0,
    };
    let mut inside = false;
    let mut found = false;
    for line in unfold(src) {
        let upper = line.trim().to_uppercase();
        if upper == "BEGIN:VEVENT" {
            inside = true;
            found = true;
            continue;
        }
        if upper == "END:VEVENT" {
            break;
        }
        if !inside {
            continue;
        }
        let Some((head, value)) = line.split_once(':') else { continue };
        let name = head.split(';').next().unwrap_or("").to_uppercase();
        let value = value.trim();
        match name.as_str() {
            "UID" => inv.uid = value.into(),
            "SUMMARY" => inv.summary = value.into(),
            "DTSTART" => {
                inv.start = value.into();
                inv.start_ms = utc_ms(value);
            }
            "DTEND" => inv.end = value.into(),
            "ORGANIZER" => {
                let lower = value.to_lowercase();
                inv.organizer = lower.strip_prefix("mailto:").unwrap_or(&lower).into();
            }
            "SEQUENCE" => inv.sequence = value.parse().unwrap_or(0),
            _ => {}
        }
    }
    (found && !inv.uid.is_empty()).then_some(inv)
}

pub fn reply(inv: &Invite, attendee: &str, accept: bool, now_ms: i64) -> String {
    let status = if accept { "ACCEPTED" } else { "DECLINED" };
    [
        "BEGIN:VCALENDAR".to_string(),
        "PRODID:-//Mailbox//EN".into(),
        "VERSION:2.0".into(),
        "METHOD:REPLY".into(),
        "BEGIN:VEVENT".into(),
        format!("UID:{}", inv.uid),
        format!("SEQUENCE:{}", inv.sequence),
        format!("DTSTAMP:{}", stamp(now_ms)),
        format!("ORGANIZER:mailto:{}", inv.organizer),
        format!("ATTENDEE;PARTSTAT={status}:mailto:{attendee}"),
        format!("SUMMARY:{}", inv.summary),
        "END:VEVENT".into(),
        "END:VCALENDAR".into(),
        String::new(),
    ]
    .join("\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cal(dtstart: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:abc\r\nSUMMARY:Plan\r\n ning\r\n{dtstart}\r\nDTEND:20261210T160000Z\r\nORGANIZER;CN=Bo:MAILTO:Bo@X.com\r\nSEQUENCE:2\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:other\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    }

    #[test]
    fn parses_utc_with_folding() {
        let i = parse(&cal("DTSTART:20261210T150000Z")).unwrap();
        assert_eq!((i.uid.as_str(), i.summary.as_str(), i.organizer.as_str(), i.sequence), ("abc", "Planning", "bo@x.com", 2));
        assert_eq!(i.start_ms, Some(1_796_914_800_000));
    }

    #[test]
    fn parses_tzid_and_date() {
        let t = parse(&cal("DTSTART;TZID=Asia/Kolkata:20261210T203000")).unwrap();
        assert_eq!((t.start.as_str(), t.start_ms), ("20261210T203000", None));
        let d = parse(&cal("DTSTART;VALUE=DATE:20261210")).unwrap();
        assert_eq!((d.start.as_str(), d.start_ms), ("20261210", None));
    }

    #[test]
    fn builds_reply() {
        let i = parse(&cal("DTSTART:20261210T150000Z")).unwrap();
        let r = reply(&i, "me@y.com", false, 1_796_914_800_000);
        assert!(r.contains("METHOD:REPLY\r\n"));
        assert!(r.contains("DTSTAMP:20261210T150000Z\r\n"));
        assert!(r.contains("ATTENDEE;PARTSTAT=DECLINED:mailto:me@y.com\r\n"));
        assert!(r.contains("ORGANIZER:mailto:bo@x.com\r\n"));
        assert!(!r.contains("other"));
    }
}
