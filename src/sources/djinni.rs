//! Djinni (djinni.co). Every search page embeds a schema.org `JobPosting`
//! list as JSON-LD, so no HTML scraping is needed and no login either.
//!
//! Search: `https://djinni.co/jobs/?primary_keyword=<category>&all_keywords=<text>&page=<n>`.
//! `primary_keyword` must be one of Djinni's category values exactly
//! ("Python", "QA Automation", "ML AI"…); an unknown value silently returns
//! unfiltered jobs, so check new ones in a browser before adding them to
//! `professions.rs`.

use anyhow::Result;
use async_trait::async_trait;
use reqwest::Url;
use serde_json::Value;

use crate::model::{Employment, Job, Query};
use crate::source::{Ctx, Source, SourceInfo};
use crate::util;

pub struct Djinni;

const SEARCH: &str = "https://djinni.co/jobs/";

#[async_trait]
impl Source for Djinni {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: "djinni",
            name: "Djinni",
            homepage: "https://djinni.co",
            coverage: "Ukrainian IT market; many remote roles open to Europe",
        }
    }

    async fn fetch(&self, ctx: &Ctx, query: &Query) -> Result<Vec<Job>> {
        let mut jobs = Vec::new();
        for search in query.searches(self.info().id) {
            for page in 1..=query.pages {
                let mut params = vec![("page", page.to_string())];
                if query.flexible {
                    // Djinni only filters part-time server-side
                    // (`employment=freelance` is ignored).
                    params.push(("employment", "parttime".to_string()));
                }
                if let Some(c) = search.category {
                    params.push(("primary_keyword", c.to_string()));
                }
                if let Some(t) = &search.text {
                    params.push(("all_keywords", t.clone()));
                }
                let url = Url::parse_with_params(SEARCH, &params)?;
                let mut found = parse(&ctx.get_text(url.as_str()).await?);
                if let Some(c) = search.category {
                    // Past the last page of a category, Djinni falls back to
                    // unfiltered jobs. Every posting carries its category,
                    // so keep only the ones that really belong to it.
                    found.retain(|j| in_category(j, c));
                }
                let last_page = found.is_empty();
                jobs.extend(found);
                if last_page {
                    break;
                }
            }
        }
        Ok(jobs)
    }
}

/// Pure function, no network: this is what the tests exercise.
pub fn parse(html: &str) -> Vec<Job> {
    let doc = scraper::Html::parse_document(html);
    let sel = scraper::Selector::parse(r#"script[type="application/ld+json"]"#).unwrap();
    let mut jobs = Vec::new();
    for script in doc.select(&sel) {
        let raw: String = script.text().collect();
        let Ok(value) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let items = match value {
            Value::Array(a) => a,
            other => vec![other],
        };
        jobs.extend(items.iter().filter_map(posting));
    }
    jobs
}

fn posting(v: &Value) -> Option<Job> {
    if v["@type"] != "JobPosting" {
        return None;
    }
    let url = v["url"].as_str()?;
    let id = v["identifier"]
        .as_str()
        .map(str::to_string)
        .or_else(|| v["identifier"].as_i64().map(|n| n.to_string()))
        .unwrap_or_else(|| url.to_string());
    let mut job = Job::new("djinni", id, v["title"].as_str()?, url);
    job.company = v["hiringOrganization"]["name"]
        .as_str()
        .unwrap_or("")
        .to_string();
    job.posted = v["datePosted"].as_str().and_then(util::parse_date);
    job.description = util::html_to_text(v["description"].as_str().unwrap_or(""));
    job.remote = v["jobLocationType"] == "TELECOMMUTE";
    job.employment = match v["employmentType"].as_str() {
        Some(s) => Employment::parse_loose(s),
        None => util::sniff_employment(&job.description),
    };
    if let Some(c) = v["category"].as_str() {
        job.tags.push(c.to_string());
    }
    job.location = locations(&v["applicantLocationRequirements"]);
    if job.location.is_empty() && job.remote {
        job.location = "Remote".into();
    }
    let pay = &v["baseSalary"]["value"];
    job.salary = util::salary_range(
        pay["minValue"].as_f64().or(pay["value"].as_f64()),
        pay["maxValue"].as_f64(),
        v["baseSalary"]["currency"].as_str(),
        pay["unitText"].as_str(),
    );
    Some(job)
}

/// `parse` stores the JSON-LD `category` (the `primary_keyword` value)
/// as the first tag.
fn in_category(job: &Job, category: &str) -> bool {
    job.tags
        .first()
        .is_some_and(|t| t.eq_ignore_ascii_case(category))
}

/// `applicantLocationRequirements` is an object or a list of them, each
/// with either a `name` or a `PostalAddress` (country code or region).
fn locations(v: &Value) -> String {
    let list = match v {
        Value::Array(a) => a.clone(),
        Value::Null => vec![],
        other => vec![other.clone()],
    };
    let mut names: Vec<String> = list
        .iter()
        .filter_map(|l| {
            let a = &l["address"];
            [
                &l["name"],
                &a["addressCountry"],
                &a["addressRegion"],
                &a["addressLocality"],
            ]
            .into_iter()
            .find_map(|x| x.as_str().filter(|s| !s.is_empty()))
            .map(str::to_string)
        })
        .collect();
    names.dedup();
    names.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fixture() {
        let jobs = parse(include_str!("../../fixtures/djinni.html"));
        assert_eq!(jobs.len(), 2);

        let j = &jobs[0];
        assert_eq!(j.id, "100001");
        assert_eq!(j.title, "Linux Administrator");
        assert_eq!(j.company, "Example Hosting");
        assert_eq!(j.employment, Employment::PartTime);
        assert_eq!(j.location, "Europe");
        assert!(j.remote);
        assert_eq!(j.salary.as_deref(), Some("$1500–2000/month"));
        assert!(j.posted.is_some());
        assert!(j.description.contains("Proxmox"));

        assert!(in_category(j, "sysadmin"));
        assert!(!in_category(&jobs[1], "Sysadmin")); // fixture has no category

        assert_eq!(jobs[1].location, "UA, PL");
        assert_eq!(jobs[1].employment, Employment::FullTime);
    }
}
