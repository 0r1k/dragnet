//! Himalayas (himalayas.app). Public JSON search API, remote jobs only.
//! Has a real `employmentType` field, so it is the best source for
//! part-time and contract roles.
//!
//! API: `https://himalayas.app/jobs/api/search?q=<text>&page=<n>`, and
//! `https://himalayas.app/jobs/api?limit=20&offset=<n>` for "latest jobs".
//! No categories, so professions are searched by text, and results are
//! re-checked with `util::matches_words` because the search is fuzzy.
//! With `Query::flexible`, searches run once per `employment_type`
//! ("Part Time", "Contractor"), which the search endpoint filters exactly.

use anyhow::Result;
use async_trait::async_trait;
use reqwest::Url;
use serde_json::Value;

use crate::model::{Employment, Job, Query};
use crate::source::{Ctx, Source, SourceInfo};
use crate::util;

pub struct Himalayas;

const SEARCH: &str = "https://himalayas.app/jobs/api/search";
const LATEST: &str = "https://himalayas.app/jobs/api";

#[async_trait]
impl Source for Himalayas {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: "himalayas",
            name: "Himalayas",
            homepage: "https://himalayas.app",
            coverage: "Remote jobs worldwide, with per-country location limits",
        }
    }

    async fn fetch(&self, ctx: &Ctx, query: &Query) -> Result<Vec<Job>> {
        let mut jobs = Vec::new();
        let types: &[Option<&str>] = if query.flexible {
            &[Some("Part Time"), Some("Contractor")]
        } else {
            &[None]
        };
        for search in query.searches(self.info().id) {
            for employment in types {
                for page in 1..=query.pages {
                    let url = match &search.text {
                        Some(t) => {
                            let mut params = vec![("q", t.to_string()), ("page", page.to_string())];
                            if let Some(e) = employment {
                                params.push(("employment_type", e.to_string()));
                            }
                            Url::parse_with_params(SEARCH, &params)?
                        }
                        None => Url::parse_with_params(
                            LATEST,
                            &[
                                ("limit", "20".to_string()),
                                ("offset", ((page - 1) * 20).to_string()),
                            ],
                        )?,
                    };
                    let found = parse(&ctx.get_json::<Value>(url.as_str()).await?);
                    let last_page = found.is_empty();
                    // Himalayas' search is fuzzy; keep what really mentions the text.
                    jobs.extend(found.into_iter().filter(|j| {
                        search
                            .text
                            .as_deref()
                            .is_none_or(|t| util::matches_words(j, t))
                    }));
                    if last_page {
                        break;
                    }
                }
            }
        }
        Ok(jobs)
    }
}

pub fn parse(body: &Value) -> Vec<Job> {
    let Some(list) = body["jobs"].as_array() else {
        return Vec::new();
    };
    list.iter().filter_map(job).collect()
}

fn job(v: &Value) -> Option<Job> {
    let url = v["applicationLink"].as_str().or(v["guid"].as_str())?;
    let url = url.split("?utm_source").next().unwrap_or(url);
    let id = v["guid"].as_str().unwrap_or(url);
    let mut job = Job::new("himalayas", id, v["title"].as_str()?, url);
    job.company = v["companyName"].as_str().unwrap_or("").to_string();
    job.remote = true;
    job.employment = Employment::parse_loose(v["employmentType"].as_str().unwrap_or(""));
    job.posted = match &v["pubDate"] {
        Value::Number(n) => n.as_i64().and_then(util::from_unix),
        Value::String(s) => util::parse_date(s),
        _ => None,
    };
    job.description = util::html_to_text(v["description"].as_str().unwrap_or(""));
    job.location = countries(&v["locationRestrictions"]);
    job.salary = util::salary_range(
        v["minSalary"].as_f64(),
        v["maxSalary"].as_f64(),
        v["currency"].as_str(),
        v["salaryPeriod"].as_str(),
    );
    if let Some(cats) = v["categories"].as_array() {
        job.tags = cats
            .iter()
            .filter_map(Value::as_str)
            .map(|c| c.replace('-', " "))
            .collect();
    }
    Some(job)
}

/// Long country lists ("all of Europe") are shortened to the first few.
fn countries(v: &Value) -> String {
    let list: Vec<&str> = v
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    match list.len() {
        0 => "Remote, anywhere".into(),
        1..=6 => list.join(", "),
        n => format!("{} +{} more", list[..5].join(", "), n - 5),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fixture() {
        let body: Value =
            serde_json::from_str(include_str!("../../fixtures/himalayas.json")).unwrap();
        let jobs = parse(&body);
        assert_eq!(jobs.len(), 2);
        let j = &jobs[0];
        assert_eq!(j.title, "Linux System Administrator");
        assert_eq!(j.company, "Example Cloud");
        assert_eq!(j.employment, Employment::PartTime);
        assert_eq!(
            j.url,
            "https://himalayas.app/companies/example-cloud/jobs/linux-sysadmin"
        );
        assert_eq!(j.location, "Romania, Poland");
        assert_eq!(j.salary.as_deref(), Some("€40k–60k/annual"));
        assert!(j.posted.is_some());
        assert_eq!(
            jobs[1].location,
            "Austria, Belgium, Bulgaria, Croatia, Cyprus +2 more"
        );
        assert_eq!(jobs[1].employment, Employment::Contract);
    }
}
