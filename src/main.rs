mod app;
mod fetch;
mod filters;
mod model;
mod professions;
mod source;
mod sources;
mod store;
mod ui;
mod util;

use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::{Parser, ValueEnum};
use ratatui::crossterm::event::{self, Event as TermEvent, KeyEventKind};
use regex::Regex;
use tokio::runtime::Runtime;
use tokio::sync::mpsc::{self, UnboundedSender};
use tokio::task::JoinHandle;

use crate::app::{Action, App};
use crate::fetch::{Event, Kind};
use crate::filters::Filters;
use crate::model::{Job, Query};
use crate::source::{Ctx, Source};
use crate::store::Store;

/// One terminal UI over many job boards.
#[derive(Parser, Debug)]
#[command(version, about)]
struct Cli {
    /// Profession to search for (ids from --list-professions). Without
    /// -p/-k the TUI resumes your last search, or asks.
    #[arg(short, long, value_name = "ID")]
    profession: Option<String>,

    /// Extra keyword; repeat for several (each is searched separately).
    #[arg(short, long = "keyword", value_name = "WORDS")]
    keywords: Vec<String>,

    /// Only use these sources (ids from --list-sources); repeat or comma-separate.
    #[arg(short, long = "source", value_name = "ID", value_delimiter = ',')]
    sources: Vec<String>,

    /// Result pages per search, for sources that paginate.
    #[arg(long, default_value_t = 2)]
    pages: u32,

    /// Always hide jobs whose text matches this regex (case-insensitive).
    #[arg(short = 'x', long, value_name = "REGEX")]
    exclude: Option<String>,

    /// Pause between two requests to the same board, in milliseconds.
    #[arg(long, default_value_t = 800)]
    delay_ms: u64,

    /// Print results to stdout instead of opening the TUI.
    #[arg(long, value_enum, value_name = "FORMAT")]
    dump: Option<Dump>,

    /// With --dump: only part-time, contract and freelance jobs.
    #[arg(long)]
    flexible: bool,

    /// With --dump: apply the filters saved from the TUI instead of the defaults.
    #[arg(long)]
    saved_filters: bool,

    /// List available sources and exit.
    #[arg(long)]
    list_sources: bool,

    /// List professions and exit.
    #[arg(long)]
    list_professions: bool,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum Dump {
    Json,
    Md,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let all = sources::all();

    // Listing commands ignore write errors so `| head` does not panic.
    let mut out = std::io::stdout().lock();
    if cli.list_sources {
        for s in &all {
            let i = s.info();
            let _ = writeln!(
                out,
                "{:<12} {:<12} {:<28} {}",
                i.id, i.name, i.homepage, i.coverage
            );
        }
        return Ok(());
    }
    if cli.list_professions {
        let mut group = "";
        for p in professions::ALL {
            if p.group != group {
                group = p.group;
                let _ = writeln!(out, "\n{group}");
            }
            let _ = writeln!(out, "  {:<18} {}", p.id, p.name);
        }
        return Ok(());
    }
    drop(out);

    let selected = select_sources(&all, &cli.sources)?;
    let exclude = cli
        .exclude
        .as_deref()
        .map(|r| Regex::new(&format!("(?i){r}")).context("bad --exclude regex"))
        .transpose()?;
    let pages = cli.pages.max(1);
    let profession = match cli.profession.as_deref() {
        Some(id) => Some(professions::find(id).with_context(|| {
            format!("unknown profession {id:?}; see dragnet --list-professions")
        })?),
        None => None,
    };
    let cli_query = (profession.is_some() || !cli.keywords.is_empty()).then(|| Query {
        profession,
        keywords: cli.keywords.clone(),
        pages,
        flexible: false,
    });
    let ctx = Arc::new(Ctx::new(Duration::from_millis(cli.delay_ms))?);
    let rt = Runtime::new()?;

    match cli.dump {
        Some(format) => {
            let mut query = cli_query
                .context("--dump needs a search: give -p <profession> and/or -k <keyword>")?;
            let mut filters = if cli.saved_filters {
                Store::new().load::<Filters>("filters.json")
            } else {
                Filters::default()
            };
            if cli.flexible {
                filters.toggle_flexible();
            }
            query.flexible = filters.wants_flexible();
            dump(&rt, &selected, ctx, query, filters, exclude, format)
        }
        None => run_tui(&rt, &selected, ctx, cli_query, exclude, pages),
    }
}

fn select_sources(all: &[Arc<dyn Source>], wanted: &[String]) -> Result<Vec<Arc<dyn Source>>> {
    if wanted.is_empty() {
        return Ok(all.to_vec());
    }
    let mut out = Vec::new();
    for w in wanted {
        match all.iter().find(|s| s.info().id == w.as_str()) {
            Some(s) => out.push(s.clone()),
            None => {
                let ids: Vec<_> = all.iter().map(|s| s.info().id).collect();
                bail!("unknown source {w:?}; available: {}", ids.join(", "));
            }
        }
    }
    Ok(out)
}

struct Runner<'a> {
    rt: &'a Runtime,
    sources: &'a [Arc<dyn Source>],
    ctx: Arc<Ctx>,
    tx: UnboundedSender<Event>,
    running: Vec<JoinHandle<()>>,
}

impl Runner<'_> {
    /// Abort whatever is still running and start `query`.
    fn search(&mut self, app: &mut App, query: Query) {
        for h in self.running.drain(..) {
            h.abort();
        }
        let generation = app.start_search(query.clone());
        self.running = fetch::spawn_all(
            self.rt.handle(),
            self.sources,
            self.ctx.clone(),
            Arc::new(query),
            generation,
            self.tx.clone(),
        );
    }
}

fn run_tui(
    rt: &Runtime,
    sources: &[Arc<dyn Source>],
    ctx: Arc<Ctx>,
    query: Option<Query>,
    exclude: Option<Regex>,
    pages: u32,
) -> Result<()> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut app = App::new(
        sources.iter().map(|s| s.info()).collect(),
        Store::new(),
        pages,
    );
    app.extra_exclude = exclude;
    let mut runner = Runner {
        rt,
        sources,
        ctx,
        tx,
        running: Vec::new(),
    };
    match query.or_else(|| app.last_search()) {
        Some(q) => {
            let q = app.with_filters(q);
            runner.search(&mut app, q)
        }
        None => app.open_search_dialog(),
    }

    let mut terminal = ratatui::init();
    let result = (|| -> Result<()> {
        loop {
            while let Ok(ev) = rx.try_recv() {
                app.handle(ev);
            }
            terminal.draw(|f| ui::draw(f, &mut app))?;
            if !event::poll(Duration::from_millis(120))? {
                continue;
            }
            let TermEvent::Key(key) = event::read()? else {
                continue;
            };
            if key.kind != KeyEventKind::Press {
                continue;
            }
            match app.on_key(key) {
                Action::Quit => return Ok(()),
                Action::Search(q) => runner.search(&mut app, q),
                Action::None => {}
            }
        }
    })();
    ratatui::restore();
    result
}

fn dump(
    rt: &Runtime,
    sources: &[Arc<dyn Source>],
    ctx: Arc<Ctx>,
    query: Query,
    filters: Filters,
    exclude: Option<Regex>,
    format: Dump,
) -> Result<()> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut app = App::new(
        sources.iter().map(|s| s.info()).collect(),
        Store::none(),
        query.pages,
    );
    app.extra_exclude = exclude;
    eprintln!("searching: {}", query.describe());
    let generation = app.start_search(query.clone());
    let _running = fetch::spawn_all(rt.handle(), sources, ctx, Arc::new(query), generation, tx);
    rt.block_on(async {
        while let Some(ev) = rx.recv().await {
            match &ev.kind {
                Kind::Done { jobs, took } => eprintln!(
                    "{}: {} jobs in {:.1}s",
                    ev.source,
                    jobs.len(),
                    took.as_secs_f32()
                ),
                Kind::Failed(e) => eprintln!("{}: FAILED {e}", ev.source),
                Kind::Started => {}
            }
            app.handle(ev);
            if !app.loading() {
                break;
            }
        }
    });
    app.filters = filters;
    app.refilter();
    let jobs: Vec<&Job> = app.view.iter().map(|&i| &app.jobs[i]).collect();
    eprintln!("{} of {} jobs pass the filters", jobs.len(), app.jobs.len());

    let mut out = std::io::stdout().lock();
    match format {
        Dump::Json => serde_json::to_writer_pretty(&mut out, &jobs)?,
        Dump::Md => {
            for j in jobs {
                let mut meta = vec![j.source.clone()];
                if j.employment != model::Employment::Unknown {
                    meta.push(j.employment.label().to_string());
                }
                if !j.location.is_empty() {
                    meta.push(j.location.clone());
                }
                if let Some(s) = &j.salary {
                    meta.push(s.clone());
                }
                let company = if j.company.is_empty() {
                    String::new()
                } else {
                    format!(" — {}", j.company)
                };
                writeln!(
                    out,
                    "- [{}]({}){} ({})",
                    j.title,
                    j.url,
                    company,
                    meta.join(", ")
                )?;
            }
        }
    }
    writeln!(out)?;
    Ok(())
}
