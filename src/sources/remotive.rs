//! Remotive (remotive.com). Public JSON API, remote jobs only.
//!
//! The public API currently returns the same short list of latest jobs
//! whatever `category` or `search` you pass (checked 2026-11-28), and
//! Remotive asks clients to call it sparingly. So this source makes one
//! request and filters locally with `util::matches_words`, like
//! `remoteok.rs`. `Query::pages` is ignored.
//!
//! API: `https://remotive.com/api/remote-jobs?limit=100`

use anyhow::Result;
use async_trait::async_trait;
use reqwest::Url;
use serde_json::Value;

use crate::model::{Employment, Job, Query};
use crate::source::{Ctx, Source, SourceInfo};
use crate::util;

pub struct Remotive;

const API: &str = "https://remotive.com/api/remote-jobs";

#[async_trait]
impl Source for Remotive {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: "remotive",
            name: "Remotive",
            homepage: "https://remotive.com",
            coverage: "Remote jobs, mostly US/worldwide; latest ~20, filtered locally",
        }
    }

    async fn fetch(&self, ctx: &Ctx, query: &Query) -> Result<Vec<Job>> {
        let texts: Vec<String> = query
            .searches(self.info().id)
            .into_iter()
            .filter_map(|s| s.text)
            .collect();
        let url = Url::parse_with_params(API, &[("limit", "100")])?;
        let body: Value = ctx.get_json(url.as_str()).await?;
        Ok(parse(&body)
            .into_iter()
            .filter(|j| texts.is_empty() || texts.iter().any(|t| util::matches_words(j, t)))
            .collect())
    }
}

pub fn parse(body: &Value) -> Vec<Job> {
    let Some(list) = body["jobs"].as_array() else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|v| {
            let id = v["id"].as_i64().map(|n| n.to_string())?;
            let mut job = Job::new("remotive", id, v["title"].as_str()?, v["url"].as_str()?);
            job.company = v["company_name"].as_str().unwrap_or("").to_string();
            job.remote = true;
            job.location = v["candidate_required_location"]
                .as_str()
                .unwrap_or("")
                .to_string();
            job.employment = Employment::parse_loose(v["job_type"].as_str().unwrap_or(""));
            job.posted = v["publication_date"].as_str().and_then(util::parse_date);
            job.salary = v["salary"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            job.description = util::html_to_text(v["description"].as_str().unwrap_or(""));
            job.tags = v["tags"]
                .as_array()
                .map(|t| {
                    t.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            Some(job)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fixture() {
        let body: Value =
            serde_json::from_str(include_str!("../../fixtures/remotive.json")).unwrap();
        let jobs = parse(&body);
        assert_eq!(jobs.len(), 1);
        let j = &jobs[0];
        assert_eq!(j.id, "2091179");
        assert_eq!(j.employment, Employment::Contract);
        assert_eq!(j.location, "Europe");
        assert_eq!(j.salary.as_deref(), Some("$50/hour"));
        assert_eq!(j.tags, ["linux", "ansible"]);
    }
}
