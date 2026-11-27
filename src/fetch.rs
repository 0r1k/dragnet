//! Runs sources concurrently (one task per source, requests inside a
//! source stay sequential so no board gets hammered) and reports progress
//! over a channel the UI drains every frame.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::runtime::Handle;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinHandle;

use crate::model::{Job, Query};
use crate::source::{Ctx, Source};

/// Every event carries the generation of the search that produced it, so
/// results of an abandoned search can be dropped.
pub struct Event {
    pub generation: u64,
    pub source: &'static str,
    pub kind: Kind,
}

pub enum Kind {
    Started,
    Done { jobs: Vec<Job>, took: Duration },
    Failed(String),
}

/// A source that takes longer than this is reported as failed.
const SOURCE_TIMEOUT: Duration = Duration::from_secs(180);

pub fn spawn_all(
    rt: &Handle,
    sources: &[Arc<dyn Source>],
    ctx: Arc<Ctx>,
    query: Arc<Query>,
    generation: u64,
    tx: UnboundedSender<Event>,
) -> Vec<JoinHandle<()>> {
    sources
        .iter()
        .map(|source| {
            let (source, ctx, query, tx) = (source.clone(), ctx.clone(), query.clone(), tx.clone());
            rt.spawn(async move {
                let id = source.info().id;
                let send = |kind| {
                    let _ = tx.send(Event {
                        generation,
                        source: id,
                        kind,
                    });
                };
                send(Kind::Started);
                let start = Instant::now();
                let result = tokio::time::timeout(SOURCE_TIMEOUT, source.fetch(&ctx, &query)).await;
                send(match result {
                    Ok(Ok(jobs)) => Kind::Done {
                        jobs,
                        took: start.elapsed(),
                    },
                    Ok(Err(e)) => Kind::Failed(format!("{e:#}")),
                    Err(_) => Kind::Failed("timed out".into()),
                });
            })
        })
        .collect()
}
