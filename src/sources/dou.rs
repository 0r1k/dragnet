//! DOU (jobs.dou.ua). Public RSS feed, one request per search. DOU only
//! returns the 25 newest matches, so `Query::pages` is ignored here.
//! It has no employment filter: with `Query::flexible` we add the words
//! postings use for it ("part-time", "часткова") to the search text.
//!
//! Feed: `https://jobs.dou.ua/vacancies/feeds/?category=<category>&search=<text>`
//! Item title format: `<Title> в <Company>, <salary?>, <City, City, віддалено?>`

use std::sync::LazyLock;

use anyhow::{Context, Result};
use async_trait::async_trait;
use regex::Regex;
use reqwest::Url;

use crate::model::{Job, Query};
use crate::source::{Ctx, Source, SourceInfo};
use crate::util;

pub struct Dou;

const FEED: &str = "https://jobs.dou.ua/vacancies/feeds/";

#[async_trait]
impl Source for Dou {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: "dou",
            name: "DOU",
            homepage: "https://jobs.dou.ua",
            coverage: "Ukrainian IT market (UA/EN), 25 newest per search",
        }
    }

    async fn fetch(&self, ctx: &Ctx, query: &Query) -> Result<Vec<Job>> {
        let mut jobs = Vec::new();
        for search in query.searches(self.info().id) {
            let texts: Vec<Option<String>> = if query.flexible {
                ["part-time", "часткова"]
                    .iter()
                    .map(|w| {
                        Some(match &search.text {
                            Some(t) => format!("{t} {w}"),
                            None => w.to_string(),
                        })
                    })
                    .collect()
            } else {
                vec![search.text.clone()]
            };
            for text in texts {
                let mut params = Vec::new();
                if let Some(c) = search.category {
                    params.push(("category", c.to_string()));
                }
                if let Some(t) = text {
                    params.push(("search", t));
                }
                let url = Url::parse_with_params(FEED, &params)?;
                jobs.extend(parse(&ctx.get_text(url.as_str()).await?)?);
            }
        }
        Ok(jobs)
    }
}

pub fn parse(xml: &str) -> Result<Vec<Job>> {
    static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/vacancies/(\d+)").unwrap());
    let doc = roxmltree::Document::parse(xml).context("DOU feed is not valid XML")?;
    let mut jobs = Vec::new();
    for item in doc.descendants().filter(|n| n.has_tag_name("item")) {
        let field = |name: &str| {
            item.children()
                .find(|c| c.has_tag_name(name))
                .and_then(|c| c.text())
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let link = field("link");
        let url = link.split('?').next().unwrap_or(&link).to_string();
        let id = ID
            .captures(&url)
            .map(|c| c[1].to_string())
            .unwrap_or_else(|| url.clone());
        let heading = util::html_to_text(&field("title"));
        let (title, company, salary, location) = split_title(&heading);

        let mut job = Job::new("dou", id, title, url);
        job.company = company;
        job.salary = salary;
        job.remote = location.contains("віддалено") || location.to_lowercase().contains("remote");
        job.location = location;
        job.posted = util::parse_date(&field("pubDate"));
        job.description = util::html_to_text(&field("description"));
        job.employment = util::sniff_employment(&format!("{}\n{}", job.title, job.description));
        jobs.push(job);
    }
    Ok(jobs)
}

/// "DevOps Engineer в Acme, від $1200, Київ, віддалено"
///   -> ("DevOps Engineer", "Acme", Some("від $1200"), "Київ, віддалено")
fn split_title(s: &str) -> (String, String, Option<String>, String) {
    let Some((title, rest)) = s.split_once(" в ") else {
        return (s.to_string(), String::new(), None, String::new());
    };
    let mut parts = rest.split(", ");
    let company = parts.next().unwrap_or("").to_string();
    let mut salary = None;
    let mut places = Vec::new();
    for p in parts {
        if p.contains(['$', '€', '₴']) || p.contains("грн") {
            salary = Some(p.to_string());
        } else {
            places.push(p);
        }
    }
    (title.to_string(), company, salary, places.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Employment;

    #[test]
    fn parses_fixture() {
        let jobs = parse(include_str!("../../fixtures/dou.xml")).unwrap();
        assert_eq!(jobs.len(), 2);
        let j = &jobs[0];
        assert_eq!(j.id, "380001");
        assert_eq!(j.title, "System Administrator");
        assert_eq!(j.company, "Example Hosting");
        assert_eq!(j.salary.as_deref(), Some("$1500–2500"));
        assert_eq!(j.location, "Київ, віддалено");
        assert!(j.remote);
        assert_eq!(
            j.url,
            "https://jobs.dou.ua/companies/example/vacancies/380001/"
        );
        assert_eq!(j.employment, Employment::PartTime);
        assert!(j.description.contains("• Proxmox"));
        assert_eq!(jobs[1].company, "Example Bank");
        assert!(!jobs[1].remote);
    }
}
