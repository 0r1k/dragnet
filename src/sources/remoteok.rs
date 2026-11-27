//! Remote OK (remoteok.com). One JSON document with the latest ~100 jobs;
//! there is no search parameter, so we filter locally with
//! [`util::matches_words`]. This is the pattern to copy for any board that
//! only offers a "latest jobs" feed.
//!
//! Terms: Remote OK asks API users to link back to the job on remoteok.com,
//! which we do (the URL we store is theirs) and to name them as the source.
//!
//! API: `https://remoteok.com/api`

use anyhow::Result;
use async_trait::async_trait;
use serde_json::Value;

use crate::model::{Job, Query};
use crate::source::{Ctx, Source, SourceInfo};
use crate::util;

pub struct RemoteOk;

const API: &str = "https://remoteok.com/api";

#[async_trait]
impl Source for RemoteOk {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: "remoteok",
            name: "Remote OK",
            homepage: "https://remoteok.com",
            coverage: "Remote jobs worldwide, latest ~100, filtered locally",
        }
    }

    async fn fetch(&self, ctx: &Ctx, query: &Query) -> Result<Vec<Job>> {
        let texts: Vec<String> = query
            .searches(self.info().id)
            .into_iter()
            .filter_map(|s| s.text)
            .collect();
        let body: Value = ctx.get_json(API).await?;
        Ok(parse(&body)
            .into_iter()
            .filter(|j| texts.is_empty() || texts.iter().any(|t| util::matches_words(j, t)))
            .collect())
    }
}

pub fn parse(body: &Value) -> Vec<Job> {
    let Some(list) = body.as_array() else {
        return Vec::new();
    };
    // The first element is a legal notice, not a job: it has no "position".
    list.iter()
        .filter_map(|v| {
            let id = v["id"]
                .as_str()
                .map(str::to_string)
                .or_else(|| v["id"].as_i64().map(|n| n.to_string()))?;
            let mut job = Job::new("remoteok", id, v["position"].as_str()?, v["url"].as_str()?);
            job.company = v["company"].as_str().unwrap_or("").to_string();
            job.remote = true;
            job.location = v["location"].as_str().unwrap_or("").to_string();
            job.posted = v["date"].as_str().and_then(util::parse_date);
            job.description = util::html_to_text(v["description"].as_str().unwrap_or(""));
            job.employment = util::sniff_employment(&format!("{}\n{}", job.title, job.description));
            job.salary = util::salary_range(
                num(&v["salary_min"]),
                num(&v["salary_max"]),
                Some("USD"),
                Some("year"),
            );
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

/// Remote OK sends numbers sometimes as numbers, sometimes as strings.
fn num(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Employment;

    #[test]
    fn parses_fixture_and_skips_notice() {
        let body: Value =
            serde_json::from_str(include_str!("../../fixtures/remoteok.json")).unwrap();
        let jobs = parse(&body);
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].salary.as_deref(), Some("$60k–90k/year"));
        assert_eq!(jobs[0].employment, Employment::PartTime);
        assert_eq!(jobs[1].salary, None);

        let only_linux: Vec<_> = jobs
            .into_iter()
            .filter(|j| util::matches_words(j, "linux"))
            .collect();
        assert_eq!(only_linux.len(), 1);
    }
}
