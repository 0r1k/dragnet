//! TEMPLATE: copy to `src/sources/<id>.rs`, then search for `TODO`.
//!
//! This file is compiled and tested together with the real sources (see
//! the bottom of `src/sources/mod.rs`), so it never goes stale. It shows
//! the most common case: a board with a plain HTML search page, parsed
//! with CSS selectors. For JSON APIs look at `himalayas.rs`; for RSS look
//! at `dou.rs`; for "latest jobs only" feeds look at `remoteok.rs`.
//!
//! Describe the endpoint here so the next person does not have to
//! rediscover it. TODO:
//! Search: `https://jobs.example.com/search?q=<kw>&page=<n>`

use anyhow::Result;
use async_trait::async_trait;
use reqwest::Url;
use scraper::{ElementRef, Html, Selector};

use crate::model::{Job, Query};
use crate::source::{Ctx, Source, SourceInfo};
use crate::util;

pub struct Example; // TODO: rename

const ID: &str = "example"; // TODO: short, lowercase, unique, never changes
const SEARCH: &str = "https://jobs.example.com/search"; // TODO

#[async_trait]
impl Source for Example {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            id: ID,
            name: "Example Jobs",                                     // TODO
            homepage: "https://jobs.example.com",                     // TODO
            coverage: "Who it is for: regions, languages, job types", // TODO
        }
    }

    async fn fetch(&self, ctx: &Ctx, query: &Query) -> Result<Vec<Job>> {
        let mut jobs = Vec::new();
        // `searches()` turns profession + keywords into concrete searches
        // for this board: a category value (if `professions.rs` has one for
        // ID), a text, both, or neither ("latest jobs").
        for search in query.searches(ID) {
            for page in 1..=query.pages {
                let mut params = vec![("page", page.to_string())];
                if let Some(c) = search.category {
                    params.push(("category", c.to_string())); // TODO: the board's parameter name
                }
                if let Some(t) = &search.text {
                    params.push(("q", t.clone())); // TODO
                }
                let url = Url::parse_with_params(SEARCH, &params)?;
                // ctx handles User-Agent, retries on 429/5xx and the pause
                // between requests. Never build your own reqwest::Client.
                let found = parse(&ctx.get_text(url.as_str()).await?);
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

/// Keep parsing pure (string in, jobs out) so it can be tested offline
/// against a fixture.
pub fn parse(html: &str) -> Vec<Job> {
    // TODO: adjust selectors to the board's markup.
    let doc = Html::parse_document(html);
    let card = Selector::parse("article.job").unwrap();
    let title = Selector::parse("a.job-title").unwrap();
    let company = Selector::parse(".company").unwrap();
    let location = Selector::parse(".location").unwrap();
    let time = Selector::parse("time").unwrap();

    doc.select(&card)
        .filter_map(|c| {
            let link = c.select(&title).next()?;
            let href = link.value().attr("href")?;
            // Relative links must become absolute: people open them in a browser.
            let url = Url::parse(SEARCH).ok()?.join(href).ok()?.to_string();
            let id = c.value().attr("data-id").unwrap_or(&url).to_string();

            let mut job = Job::new(ID, id, text(link), url);
            job.company = c.select(&company).next().map(text).unwrap_or_default();
            job.location = c.select(&location).next().map(text).unwrap_or_default();
            job.remote = job.location.to_lowercase().contains("remote");
            job.posted = c
                .select(&time)
                .next()
                .and_then(|t| t.value().attr("datetime"))
                .and_then(util::parse_date);
            // No employment field on the board? Guess it from the text.
            job.employment = util::sniff_employment(&job.title);
            Some(job)
        })
        .collect()
}

fn text(el: ElementRef) -> String {
    util::html_to_text(&el.inner_html())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Employment;

    // A real source keeps this in `fixtures/<id>.html` and loads it with
    // include_str!("../../fixtures/<id>.html"). Write the fixture by hand
    // (or trim a saved page to 2-3 cards) and replace real people and
    // companies with made-up ones.
    const FIXTURE: &str = r#"
        <main>
          <article class="job" data-id="42">
            <a class="job-title" href="/jobs/42">Linux Administrator (part-time)</a>
            <span class="company">Example Hosting</span>
            <span class="location">Remote, EU</span>
            <time datetime="2026-11-20T10:00:00Z">a week ago</time>
          </article>
          <article class="job" data-id="43">
            <a class="job-title" href="https://jobs.example.com/jobs/43">DevOps Engineer</a>
          </article>
        </main>"#;

    #[test]
    fn parses_fixture() {
        let jobs = parse(FIXTURE);
        assert_eq!(jobs.len(), 2);
        assert_eq!(jobs[0].id, "42");
        assert_eq!(jobs[0].url, "https://jobs.example.com/jobs/42");
        assert_eq!(jobs[0].company, "Example Hosting");
        assert!(jobs[0].remote);
        assert_eq!(jobs[0].employment, Employment::PartTime);
        assert!(jobs[0].posted.is_some());
        assert_eq!(jobs[1].company, "");
    }
}
