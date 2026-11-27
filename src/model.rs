//! The data every source produces and consumes. If you are adding a
//! source, this file and `source.rs` are the only two you need to read.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::professions::Profession;

/// How the job is engaged. Boards spell this a dozen ways; use
/// [`Employment::parse_loose`] to map their string, or
/// [`crate::util::sniff_employment`] to guess it from the text.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum Employment {
    #[default]
    Unknown,
    FullTime,
    PartTime,
    Contract,
    Freelance,
    Internship,
}

impl Employment {
    /// Display order in the filter panel.
    pub const ALL: [Self; 6] = [
        Self::FullTime,
        Self::PartTime,
        Self::Contract,
        Self::Freelance,
        Self::Internship,
        Self::Unknown,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "not stated",
            Self::FullTime => "full-time",
            Self::PartTime => "part-time",
            Self::Contract => "contract",
            Self::Freelance => "freelance",
            Self::Internship => "internship",
        }
    }

    /// Accepts `PART_TIME`, `Part Time`, `part-time`, `CONTRACTOR`, `Temporary`, …
    pub fn parse_loose(s: &str) -> Self {
        let s = s.to_lowercase().replace(['_', '-'], " ");
        if s.contains("part") {
            Self::PartTime
        } else if s.contains("full") {
            Self::FullTime
        } else if s.contains("freelanc") {
            Self::Freelance
        } else if s.contains("contract") || s.contains("temporary") || s.contains("temp ") {
            Self::Contract
        } else if s.contains("intern") || s.contains("trainee") {
            Self::Internship
        } else {
            Self::Unknown
        }
    }

    /// Anything that is not a classic 40-hour employment.
    pub fn is_flexible(self) -> bool {
        matches!(self, Self::PartTime | Self::Contract | Self::Freelance)
    }
}

/// Level of the role. Few boards state it, so the app guesses it from the
/// title ([`crate::util::sniff_seniority`]) when a source leaves it at
/// `Unknown`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum Seniority {
    #[default]
    Unknown,
    Junior,
    Middle,
    Senior,
    Lead,
}

impl Seniority {
    pub const ALL: [Self; 5] = [
        Self::Junior,
        Self::Middle,
        Self::Senior,
        Self::Lead,
        Self::Unknown,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Unknown => "not stated",
            Self::Junior => "junior / intern",
            Self::Middle => "middle",
            Self::Senior => "senior",
            Self::Lead => "lead / principal",
        }
    }
}

/// One vacancy, normalised. Only `source`, `id`, `title` and `url` are
/// required; leave anything the board does not give you at its default.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Job {
    /// `SourceInfo::id` of the source that produced it.
    pub source: String,
    /// Stable id inside that source (board id, slug, or the URL itself).
    pub id: String,
    pub title: String,
    pub company: String,
    /// Free text as the board writes it: "Kyiv, remote", "Europe", "Berlin, Germany".
    pub location: String,
    pub remote: bool,
    pub employment: Employment,
    /// Leave `Unknown` unless the board has a field for it; the app
    /// guesses from the title.
    pub seniority: Seniority,
    /// Human-readable, e.g. "$1500–2000/month". `None` when the board hides it.
    pub salary: Option<String>,
    pub posted: Option<DateTime<Utc>>,
    /// Link a person can open in a browser. Also used to de-duplicate.
    pub url: String,
    pub tags: Vec<String>,
    /// Plain text (run HTML through [`crate::util::html_to_text`]).
    pub description: String,
}

impl Job {
    pub fn new(
        source: &str,
        id: impl Into<String>,
        title: impl Into<String>,
        url: impl Into<String>,
    ) -> Self {
        Self {
            source: source.to_string(),
            id: id.into(),
            title: title.into().trim().to_string(),
            url: url.into(),
            ..Self::default()
        }
    }

    /// Lowercased text the filters search in.
    pub fn haystack(&self) -> String {
        format!(
            "{}\n{}\n{}\n{}\n{}\n{}\n{}",
            self.title,
            self.company,
            self.location,
            self.employment.label(),
            self.source,
            self.tags.join(" "),
            self.description
        )
        .to_lowercase()
    }
}

/// What the user asked for: a profession from the catalogue, free-text
/// keywords, or both. Sources should not interpret it themselves; call
/// [`Query::searches`] and run one request (or one paginated series) per
/// returned [`Search`].
#[derive(Debug, Clone)]
pub struct Query {
    pub profession: Option<&'static Profession>,
    /// Extra keywords, each searched separately ("django", "fastapi").
    pub keywords: Vec<String>,
    /// Upper bound of result pages per search, for boards that paginate.
    pub pages: u32,
    /// The user filters out full-time jobs and wants part-time, contract
    /// or freelance ones. If your board can filter by employment type
    /// server-side, do it when this is set: otherwise those jobs rarely
    /// make it into the first pages. (The app filters locally anyway, so
    /// ignoring it is never wrong, only less complete.)
    pub flexible: bool,
}

/// One search, already resolved for a particular source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Search {
    /// The board's own category value for the profession
    /// (Djinni `primary_keyword`, DOU `category`, …), when it has one.
    pub category: Option<&'static str>,
    /// Free text to search for. `None` together with `category: None`
    /// means "latest jobs, no filter".
    pub text: Option<String>,
}

impl Query {
    /// Turn the query into concrete searches for `source`:
    ///
    /// - keywords given → one search per keyword, inside the profession's
    ///   category for this board if it has one;
    /// - only a profession, and the board has a category for it → one
    ///   search by category;
    /// - only a profession, no category on this board → one text search
    ///   per `Profession::search` phrase;
    /// - nothing → a single "latest jobs" search.
    pub fn searches(&self, source: &str) -> Vec<Search> {
        let category = self.profession.and_then(|p| p.category(source));
        let texts: Vec<String> = if !self.keywords.is_empty() {
            self.keywords.clone()
        } else if category.is_none() {
            self.profession
                .map(|p| p.search.iter().map(|s| s.to_string()).collect())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        if texts.is_empty() {
            return vec![Search {
                category,
                text: None,
            }];
        }
        texts
            .into_iter()
            .map(|t| Search {
                category,
                text: Some(t),
            })
            .collect()
    }

    /// "Python developer · django, fastapi"
    pub fn describe(&self) -> String {
        let kw = self.keywords.join(", ");
        let base = match (self.profession, kw.is_empty()) {
            (Some(p), true) => p.name.to_string(),
            (Some(p), false) => format!("{} · {kw}", p.name),
            (None, false) => kw,
            (None, true) => "all jobs".into(),
        };
        if self.flexible {
            format!("{base} · part-time/contract")
        } else {
            base
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::professions;

    fn q(profession: Option<&str>, keywords: &[&str]) -> Query {
        Query {
            profession: profession.map(|id| professions::find(id).unwrap()),
            keywords: keywords.iter().map(|s| s.to_string()).collect(),
            pages: 1,
            flexible: false,
        }
    }

    #[test]
    fn category_only_when_board_has_it() {
        let s = q(Some("python"), &[]).searches("djinni");
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].category, Some("Python"));
        assert_eq!(s[0].text, None);
    }

    #[test]
    fn falls_back_to_text_without_category() {
        let s = q(Some("python"), &[]).searches("himalayas");
        assert!(!s.is_empty());
        assert!(s.iter().all(|s| s.category.is_none() && s.text.is_some()));
    }

    #[test]
    fn keywords_refine_inside_category() {
        let s = q(Some("python"), &["django", "fastapi"]).searches("djinni");
        assert_eq!(s.len(), 2);
        assert!(s.iter().all(|s| s.category == Some("Python")));
        assert_eq!(s[1].text.as_deref(), Some("fastapi"));
    }

    #[test]
    fn empty_query_is_latest() {
        assert_eq!(
            q(None, &[]).searches("dou"),
            vec![Search {
                category: None,
                text: None
            }]
        );
    }
}
