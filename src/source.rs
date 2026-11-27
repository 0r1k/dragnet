//! The contract between dragnet and a job board.
//!
//! A source is any type that implements [`Source`]. It gets a shared HTTP
//! context ([`Ctx`]) and the user's [`Query`], and returns normalised
//! [`Job`]s. Everything else (de-duplication, filtering, sorting, the UI,
//! JSON/Markdown export) is done for you.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use reqwest::{StatusCode, header};
use serde::de::DeserializeOwned;

use crate::model::{Job, Query};

/// Static description of a source, shown by `dragnet --list-sources`.
#[derive(Debug, Clone, Copy)]
pub struct SourceInfo {
    /// Short, lowercase, unique. Used in `--source <id>`, in `Job::source`
    /// and as the colour key in the UI. Never change it after release.
    pub id: &'static str,
    /// Display name.
    pub name: &'static str,
    pub homepage: &'static str,
    /// One line on who the board is for: regions, languages, kind of jobs.
    pub coverage: &'static str,
}

#[async_trait]
pub trait Source: Send + Sync {
    fn info(&self) -> SourceInfo;

    /// Fetch and parse. Return `Err` only when the whole source failed;
    /// an empty `Vec` is a valid "nothing found". Do not de-duplicate
    /// across keywords: the app does that by URL.
    async fn fetch(&self, ctx: &Ctx, query: &Query) -> Result<Vec<Job>>;
}

/// Shared HTTP client with the politeness rules baked in: a real
/// User-Agent, timeouts, retries with back-off on 429/5xx, and a pause
/// after every request. Always go through it instead of building your own
/// client, so every source behaves the same towards the boards.
pub struct Ctx {
    client: reqwest::Client,
    delay: Duration,
    retries: u32,
}

pub const USER_AGENT: &str = concat!(
    "Mozilla/5.0 (X11; Linux x86_64) dragnet/",
    env!("CARGO_PKG_VERSION"),
    " (terminal job aggregator)"
);

impl Ctx {
    pub fn new(delay: Duration) -> Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(25))
            .connect_timeout(Duration::from_secs(10))
            .gzip(true)
            .build()?;
        Ok(Self {
            client,
            delay,
            retries: 3,
        })
    }

    /// The underlying client, for the rare request `get_text`/`get_json`
    /// cannot express (POST bodies, custom headers). Call [`Ctx::pause`]
    /// after using it.
    #[allow(dead_code)] // public API for sources that need POST or custom headers
    pub fn client(&self) -> &reqwest::Client {
        &self.client
    }

    /// Sleep for the configured politeness delay.
    pub async fn pause(&self) {
        tokio::time::sleep(self.delay).await;
    }

    pub async fn get_text(&self, url: &str) -> Result<String> {
        let resp = self
            .send(url, "text/html,application/xhtml+xml,application/xml,*/*")
            .await?;
        let body = resp
            .text()
            .await
            .with_context(|| format!("reading {url}"))?;
        self.pause().await;
        Ok(body)
    }

    pub async fn get_json<T: DeserializeOwned>(&self, url: &str) -> Result<T> {
        let resp = self.send(url, "application/json").await?;
        let body = resp
            .bytes()
            .await
            .with_context(|| format!("reading {url}"))?;
        self.pause().await;
        serde_json::from_slice(&body).with_context(|| format!("decoding JSON from {url}"))
    }

    async fn send(&self, url: &str, accept: &str) -> Result<reqwest::Response> {
        let mut attempt = 0;
        loop {
            let resp = self
                .client
                .get(url)
                .header(header::ACCEPT, accept)
                .header(header::ACCEPT_LANGUAGE, "en-US,en;q=0.8")
                .send()
                .await
                .with_context(|| format!("GET {url}"))?;
            let status = resp.status();
            if status.is_success() {
                return Ok(resp);
            }
            let retryable = status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error();
            if !retryable || attempt >= self.retries {
                bail!("GET {url}: HTTP {status}");
            }
            let wait = retry_after(&resp).unwrap_or(Duration::from_secs(2u64 << attempt));
            tokio::time::sleep(wait.min(Duration::from_secs(30))).await;
            attempt += 1;
        }
    }
}

fn retry_after(resp: &reqwest::Response) -> Option<Duration> {
    resp.headers()
        .get(header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()
        .map(Duration::from_secs)
}
