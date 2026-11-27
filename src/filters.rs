//! Everything that hides jobs from the list. Each filter can be switched
//! on and off independently in the filter panel (`f`) and is saved
//! between runs.

use std::collections::{BTreeSet, HashSet};
use std::sync::LazyLock;

use chrono::{DateTime, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::model::{Employment, Job, Seniority};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MaxAge {
    #[default]
    Any,
    Day,
    ThreeDays,
    Week,
    TwoWeeks,
    Month,
}

impl MaxAge {
    const ALL: [Self; 6] = [
        Self::Any,
        Self::Day,
        Self::ThreeDays,
        Self::Week,
        Self::TwoWeeks,
        Self::Month,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "any time",
            Self::Day => "last 24 hours",
            Self::ThreeDays => "last 3 days",
            Self::Week => "last 7 days",
            Self::TwoWeeks => "last 14 days",
            Self::Month => "last 30 days",
        }
    }

    fn short(self) -> &'static str {
        match self {
            Self::Any => "",
            Self::Day => "≤24h",
            Self::ThreeDays => "≤3d",
            Self::Week => "≤7d",
            Self::TwoWeeks => "≤14d",
            Self::Month => "≤30d",
        }
    }

    fn hours(self) -> Option<i64> {
        match self {
            Self::Any => None,
            Self::Day => Some(24),
            Self::ThreeDays => Some(72),
            Self::Week => Some(168),
            Self::TwoWeeks => Some(336),
            Self::Month => Some(720),
        }
    }

    pub fn step(self, forward: bool) -> Self {
        let i = Self::ALL.iter().position(|a| *a == self).unwrap_or(0);
        let n = Self::ALL.len();
        Self::ALL[if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        }]
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filters {
    pub hidden_employment: BTreeSet<Employment>,
    pub hidden_seniority: BTreeSet<Seniority>,
    pub hidden_sources: BTreeSet<String>,
    pub max_age: MaxAge,
    pub remote_only: bool,
    pub with_salary: bool,
    pub starred_only: bool,
    pub hide_opened: bool,
    pub hide_military: bool,
    /// Comma-separated; a job passes if its location contains any of them.
    pub location: String,
    /// Comma-separated; a job is hidden if its text contains any of them.
    pub exclude: String,
    /// The quick `/` filter. Not saved.
    #[serde(skip)]
    pub text: String,
}

impl Default for Filters {
    fn default() -> Self {
        Self {
            hidden_employment: BTreeSet::new(),
            hidden_seniority: BTreeSet::new(),
            hidden_sources: BTreeSet::new(),
            max_age: MaxAge::Any,
            remote_only: false,
            with_salary: false,
            starred_only: false,
            hide_opened: false,
            hide_military: true,
            location: String::new(),
            exclude: String::new(),
            text: String::new(),
        }
    }
}

/// Per-user marks the filters need to see.
pub struct Marks<'a> {
    pub starred: &'a HashSet<String>,
    pub opened: &'a HashSet<String>,
}

static MILITARY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)\bmilitary\b|armed forces|\bdefen[cs]e (?:industry|sector|contractor|ministry|forces|company|tech)",
        r"|(?:ministry|department) of defen[cs]e|\bweapons?\b|munitions?|warfare|\barmy\b|\bnato\b",
        r"|ЗСУ|збройн\w* сил|бригад|оборон|військов|армійськ|сил безпілотних|миноборон",
    ))
    .unwrap()
});

impl Filters {
    /// `hay` is `job.haystack()`, passed in so callers can cache it.
    pub fn matches(&self, job: &Job, hay: &str, marks: &Marks, now: DateTime<Utc>) -> bool {
        if self.hidden_employment.contains(&job.employment)
            || self.hidden_seniority.contains(&job.seniority)
            || self.hidden_sources.contains(&job.source)
        {
            return false;
        }
        if self.remote_only && !job.remote {
            return false;
        }
        if self.with_salary && job.salary.is_none() {
            return false;
        }
        if self.starred_only && !marks.starred.contains(&job.url) {
            return false;
        }
        if self.hide_opened && marks.opened.contains(&job.url) {
            return false;
        }
        if let Some(h) = self.max_age.hours() {
            // Jobs without a date are kept: hiding them would empty some boards.
            if job.posted.is_some_and(|p| (now - p).num_hours() > h) {
                return false;
            }
        }
        if self.hide_military && MILITARY.is_match(hay) {
            return false;
        }
        let places = split_list(&self.location);
        if !places.is_empty() {
            let loc = job.location.to_lowercase();
            if !places.iter().any(|p| loc.contains(p.as_str())) {
                return false;
            }
        }
        if split_list(&self.exclude)
            .iter()
            .any(|w| hay.contains(w.as_str()))
        {
            return false;
        }
        let (must, must_not) = parse_text(&self.text);
        must.iter().all(|t| hay.contains(t.as_str()))
            && !must_not.iter().any(|t| hay.contains(t.as_str()))
    }

    /// Full-time is filtered out and some flexible type is still shown:
    /// worth asking the boards for part-time/contract jobs specifically.
    pub fn wants_flexible(&self) -> bool {
        self.hidden_employment.contains(&Employment::FullTime)
            && Employment::ALL
                .iter()
                .any(|e| e.is_flexible() && !self.hidden_employment.contains(e))
    }

    /// `p`: show only part-time/contract/freelance, or undo that.
    pub fn toggle_flexible(&mut self) {
        let flexible_only: BTreeSet<_> = Employment::ALL
            .into_iter()
            .filter(|e| !e.is_flexible())
            .collect();
        if self.hidden_employment == flexible_only {
            self.hidden_employment.clear();
        } else {
            self.hidden_employment = flexible_only;
        }
    }

    /// Short chips for the header, one per active filter.
    pub fn summary(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.hidden_employment.is_empty() {
            out.push(shown(&Employment::ALL, &self.hidden_employment, |e| {
                e.label()
            }));
        }
        if !self.hidden_seniority.is_empty() {
            out.push(shown(&Seniority::ALL, &self.hidden_seniority, |s| {
                s.label()
            }));
        }
        if self.max_age != MaxAge::Any {
            out.push(self.max_age.short().into());
        }
        if self.remote_only {
            out.push("remote".into());
        }
        if self.with_salary {
            out.push("salary".into());
        }
        if self.starred_only {
            out.push("★".into());
        }
        if self.hide_opened {
            out.push("unopened".into());
        }
        if !self.location.trim().is_empty() {
            out.push(format!("in {}", self.location.trim()));
        }
        if !self.exclude.trim().is_empty() {
            out.push(format!("−{}", self.exclude.trim()));
        }
        if !self.hidden_sources.is_empty() {
            out.push(format!("−{} src", self.hidden_sources.len()));
        }
        if self.hide_military {
            out.push("no military".into());
        }
        out
    }
}

fn shown<T: Copy + Ord>(all: &[T], hidden: &BTreeSet<T>, label: fn(T) -> &'static str) -> String {
    let labels: Vec<_> = all
        .iter()
        .filter(|x| !hidden.contains(x))
        .map(|x| label(*x))
        .collect();
    if labels.is_empty() {
        "nothing".into()
    } else {
        labels.join("·")
    }
}

pub fn split_list(s: &str) -> Vec<String> {
    s.split(',')
        .map(|p| p.trim().to_lowercase())
        .filter(|p| !p.is_empty())
        .collect()
}

/// `devops remote -kubernetes` → must contain "devops" and "remote", must
/// not contain "kubernetes".
fn parse_text(s: &str) -> (Vec<String>, Vec<String>) {
    let mut must = Vec::new();
    let mut must_not = Vec::new();
    for term in s.to_lowercase().split_whitespace() {
        match term.strip_prefix('-') {
            Some(t) if !t.is_empty() => must_not.push(t.to_string()),
            Some(_) => {}
            None => must.push(term.to_string()),
        }
    }
    (must, must_not)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(f: &Filters, job: &Job) -> bool {
        let empty = HashSet::new();
        let marks = Marks {
            starred: &empty,
            opened: &empty,
        };
        f.matches(job, &job.haystack(), &marks, Utc::now())
    }

    fn job(title: &str) -> Job {
        let mut j = Job::new("t", title, title, title);
        j.location = "Warsaw, Poland".into();
        j
    }

    #[test]
    fn military_hidden_by_default() {
        let f = Filters::default();
        assert!(!check(&f, &job("DevOps for the Ministry of Defence")));
        assert!(!check(&f, &job("DevOps в 414 окрема бригада")));
        assert!(check(&f, &job("DDoS defense engineer")));
        let off = Filters {
            hide_military: false,
            ..Filters::default()
        };
        assert!(check(&off, &job("Military logistics DevOps")));
    }

    #[test]
    fn location_and_exclude_lists() {
        let f = Filters {
            location: "germany, poland".into(),
            exclude: "kubernetes".into(),
            ..Filters::default()
        };
        assert!(check(&f, &job("Linux admin")));
        assert!(!check(&f, &job("Kubernetes admin")));
        let mut far = job("Linux admin");
        far.location = "Austin, TX".into();
        assert!(!check(&f, &far));
    }

    #[test]
    fn flexible_toggle_round_trips() {
        let mut f = Filters::default();
        f.toggle_flexible();
        let mut pt = job("x");
        pt.employment = Employment::PartTime;
        assert!(check(&f, &pt));
        assert!(!check(&f, &job("y")));
        f.toggle_flexible();
        assert!(f.hidden_employment.is_empty());
    }

    #[test]
    fn age_keeps_undated() {
        let f = Filters {
            max_age: MaxAge::Day,
            ..Filters::default()
        };
        let mut old = job("old");
        old.posted = Some(Utc::now() - chrono::Duration::days(3));
        assert!(!check(&f, &old));
        assert!(check(&f, &job("undated")));
    }
}
