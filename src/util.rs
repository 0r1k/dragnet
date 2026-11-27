//! Helpers that most sources need. Prefer these over hand-rolled versions
//! so every source cleans text and dates the same way.

use std::sync::LazyLock;

use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeZone, Utc};
use regex::Regex;

use crate::model::{Employment, Job, Seniority};

/// HTML (or entity-escaped HTML, or plain text) to readable plain text:
/// paragraphs and list items keep their line breaks, entities are decoded,
/// runs of blank lines collapse to one.
pub fn html_to_text(input: &str) -> String {
    static BREAK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)<\s*(br\s*/?|/p|/div|/ul|/ol|/h[1-6]|/tr|/blockquote)\s*>").unwrap()
    });
    static ITEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<\s*li[^>]*>").unwrap());

    // Some feeds escape their HTML twice ("&lt;p&gt;"). Decode once first.
    let mut s = input.to_string();
    if s.contains("&lt;") && !s.contains('<') {
        s = decode(&s);
    }
    let s = ITEM.replace_all(&s, "\n• ");
    let s = BREAK.replace_all(&s, "\n");
    tidy(&decode(&s))
}

/// Decode entities and drop tags.
fn decode(s: &str) -> String {
    scraper::Html::parse_fragment(s)
        .root_element()
        .text()
        .collect()
}

fn tidy(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut blank = 0;
    for line in s.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            blank += 1;
            continue;
        }
        // List items stay tight even after a paragraph break.
        if line.starts_with('•') {
            blank = 0;
        }
        if !out.is_empty() {
            out.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        out.push_str(&line);
        blank = 0;
    }
    out
}

/// Parse the date formats boards actually send: RFC 3339, RFC 2822 (RSS),
/// naive ISO datetimes (assumed UTC), plain dates, and Unix seconds.
pub fn parse_date(s: &str) -> Option<DateTime<Utc>> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(d) = DateTime::parse_from_rfc3339(s) {
        return Some(d.with_timezone(&Utc));
    }
    if let Ok(d) = DateTime::parse_from_rfc2822(s) {
        return Some(d.with_timezone(&Utc));
    }
    for fmt in [
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M:%S",
    ] {
        if let Ok(d) = NaiveDateTime::parse_from_str(s, fmt) {
            return Some(Utc.from_utc_datetime(&d));
        }
    }
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Some(Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0)?));
    }
    s.parse::<i64>().ok().and_then(from_unix)
}

pub fn from_unix(secs: i64) -> Option<DateTime<Utc>> {
    Utc.timestamp_opt(secs, 0).single()
}

/// Guess the employment type from free text when the board has no field
/// for it. Part-time signals win over full-time ones ("full- or part-time"
/// counts as part-time), because that is what people filter for.
pub fn sniff_employment(text: &str) -> Employment {
    static PART: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)part[- ]?time|\bteilzeit\b|частков\w* зайнят|неповн\w* (?:день|зайнят)|fractional").unwrap()
    });
    // "20 hours per week" is part-time, "40 hours per week" is not.
    static HOURS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)\b(\d{1,2})\s*(?:h|hrs|hours|годин)\w*\s*(?:per|a|/|на)\s*(?:week|тиждень)",
        )
        .unwrap()
    });
    let short_week = HOURS
        .captures_iter(text)
        .filter_map(|c| c[1].parse::<u32>().ok())
        .any(|h| h < 32);
    static FREE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bfreelanc|фриланс").unwrap());
    static CONTRACT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:b2b )?contract(?:or)? (?:role|position|basis)|fixed[- ]term").unwrap()
    });
    static FULL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)full[- ]?time|повн\w* зайнят|vollzeit").unwrap());
    if PART.is_match(text) || short_week {
        Employment::PartTime
    } else if FREE.is_match(text) {
        Employment::Freelance
    } else if CONTRACT.is_match(text) {
        Employment::Contract
    } else if FULL.is_match(text) {
        Employment::FullTime
    } else {
        Employment::Unknown
    }
}

/// Guess the level from a job title. Checked from the top down, so
/// "Senior/Lead" is Lead and "Middle/Senior" is Senior.
pub fn sniff_seniority(title: &str) -> Seniority {
    static LEAD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:lead|principal|head|staff|chief|director|cto|vp)\b|тімлід|тимлид|керівник|руководител").unwrap()
    });
    static SENIOR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\b(?:senior|sr\.?)(?:\W|$)|сеньйор|старш").unwrap());
    static MIDDLE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:middle|mid|mid-level|intermediate|regular)\b").unwrap()
    });
    static JUNIOR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:junior|jr\.?|intern|internship|trainee|graduate|entry[- ]level|werkstudent\S*|student)(?:\W|$)|молодш|стажер|стажист").unwrap()
    });
    if LEAD.is_match(title) {
        Seniority::Lead
    } else if SENIOR.is_match(title) {
        Seniority::Senior
    } else if MIDDLE.is_match(title) {
        Seniority::Middle
    } else if JUNIOR.is_match(title) {
        Seniority::Junior
    } else {
        Seniority::Unknown
    }
}

/// True if every word of `keyword` occurs in the job. Use it to tighten a
/// board whose own search is fuzzy ("linux administrator" returning
/// WordPress jobs).
///
/// Words match whole (so "go" does not match "good"), and generic words
/// like "developer" or "senior" are ignored unless nothing else is left,
/// so "python developer" also keeps "Backend Engineer (Python)".
pub fn matches_words(job: &Job, keyword: &str) -> bool {
    const GENERIC: &[&str] = &[
        "developer",
        "engineer",
        "dev",
        "manager",
        "specialist",
        "senior",
        "junior",
        "middle",
        "lead",
        "and",
        "or",
        "the",
        "of",
        "for",
    ];
    let keyword = keyword.to_lowercase();
    let all: Vec<&str> = keyword.split_whitespace().collect();
    let specific: Vec<&str> = all
        .iter()
        .copied()
        .filter(|w| !GENERIC.contains(w))
        .collect();
    let words = if specific.is_empty() { all } else { specific };
    let hay = job.haystack();
    words.iter().all(|w| contains_word(&hay, w))
}

/// `needle` occurs in `hay` with no letter or digit right before or after it.
pub fn contains_word(hay: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    hay.match_indices(needle).any(|(i, _)| {
        let before = hay[..i].chars().next_back();
        let after = hay[i + needle.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// "$1500–2000/month" from the usual min/max/currency/period quadruple.
pub fn salary_range(
    min: Option<f64>,
    max: Option<f64>,
    currency: Option<&str>,
    period: Option<&str>,
) -> Option<String> {
    let fmt = |v: f64| {
        if v >= 10_000.0 {
            format!("{}k", (v / 1000.0).round())
        } else {
            format!("{}", v.round())
        }
    };
    let min = min.filter(|v| *v > 0.0);
    let max = max.filter(|v| *v > 0.0);
    let amount = match (min, max) {
        (Some(a), Some(b)) if a != b => format!("{}–{}", fmt(a), fmt(b)),
        (Some(a), _) | (None, Some(a)) => fmt(a),
        (None, None) => return None,
    };
    let cur = match currency.unwrap_or("").to_uppercase().as_str() {
        "USD" => "$".to_string(),
        "EUR" => "€".to_string(),
        "GBP" => "£".to_string(),
        "" => String::new(),
        other => format!("{other} "),
    };
    let per = period
        .map(|p| format!("/{}", p.to_lowercase()))
        .unwrap_or_default();
    Some(format!("{cur}{amount}{per}"))
}

/// Compact age for list rows: "5m", "3h", "2d", "6w".
pub fn age(posted: Option<DateTime<Utc>>) -> String {
    let Some(p) = posted else {
        return "  ".into();
    };
    let mins = (Utc::now() - p).num_minutes().max(0);
    match mins {
        0..60 => format!("{mins}m"),
        60..1440 => format!("{}h", mins / 60),
        1440..20160 => format!("{}d", mins / 1440),
        _ => format!("{}w", mins / 10080),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_to_text_keeps_structure() {
        let t = html_to_text("<p>Hello&nbsp;<b>world</b></p><ul><li>one</li><li>two</li></ul>");
        assert_eq!(t, "Hello world\n• one\n• two");
    }

    #[test]
    fn html_to_text_double_escaped() {
        assert_eq!(html_to_text("&lt;p&gt;A &amp;amp; B&lt;/p&gt;"), "A & B");
    }

    #[test]
    fn html_to_text_plain_passthrough() {
        assert_eq!(html_to_text("line 1\n\n\n\nline 2"), "line 1\n\nline 2");
    }

    #[test]
    fn dates() {
        assert!(parse_date("Fri, 27 Nov 2026 19:04:00 +0200").is_some());
        assert!(parse_date("2026-11-13T09:38:21.750359").is_some());
        assert!(parse_date("2026-11-26T15:40:28+00:00").is_some());
        assert!(parse_date("1795112013").is_some());
        assert!(parse_date("yesterday").is_none());
    }

    #[test]
    fn sniffing() {
        assert_eq!(
            sniff_employment("Part-time, 20 hours"),
            Employment::PartTime
        );
        assert_eq!(
            sniff_employment("робота 20 годин на тиждень"),
            Employment::PartTime
        );
        assert_eq!(
            sniff_employment("full-time position (40 hours per week)"),
            Employment::FullTime
        );
        assert_eq!(sniff_employment("freelance project"), Employment::Freelance);
        assert_eq!(sniff_employment("nothing here"), Employment::Unknown);
    }

    #[test]
    fn word_matching() {
        let mut j = Job::new("t", "1", "Backend Engineer (Go)", "u");
        j.description = "We use Node.js and C# too. Good pay.".into();
        assert!(matches_words(&j, "go developer"));
        assert!(matches_words(&j, "node.js"));
        assert!(matches_words(&j, "c#"));
        assert!(!matches_words(&j, "goo"));
        assert!(!matches_words(&j, "rust developer"));
        assert!(matches_words(&j, "engineer")); // only generic words: use them
        assert!(contains_word("ci/cd and k8s", "k8s"));
        assert!(!contains_word("google", "go"));
    }

    #[test]
    fn seniority() {
        assert_eq!(sniff_seniority("Senior DevOps Engineer"), Seniority::Senior);
        assert_eq!(sniff_seniority("Middle/Senior Python"), Seniority::Senior);
        assert_eq!(sniff_seniority("DevOps Team Lead"), Seniority::Lead);
        assert_eq!(sniff_seniority("Junior QA"), Seniority::Junior);
        assert_eq!(sniff_seniority("Sr. Java Developer"), Seniority::Senior);
        assert_eq!(sniff_seniority("Leading edge DevOps"), Seniority::Unknown);
        assert_eq!(sniff_seniority("Werkstudent:in DevOps"), Seniority::Junior);
        assert_eq!(
            sniff_seniority("Системний адміністратор"),
            Seniority::Unknown
        );
    }

    #[test]
    fn salary() {
        assert_eq!(
            salary_range(Some(1500.0), Some(2000.0), Some("USD"), Some("MONTH")).as_deref(),
            Some("$1500–2000/month")
        );
        assert_eq!(salary_range(Some(0.0), None, None, None), None);
    }
}
