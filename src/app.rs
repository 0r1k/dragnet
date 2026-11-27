//! UI state and key handling. Rendering lives in `ui.rs`.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::Duration;

use chrono::Utc;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::ListState;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::fetch::{Event, Kind};
use crate::filters::{Filters, Marks};
use crate::model::{Employment, Job, Query, Seniority};
use crate::professions::{self, Profession};
use crate::source::SourceInfo;
use crate::store::Store;
use crate::util;

const STARRED: &str = "starred.json";
const OPENED: &str = "opened.json";
const FILTERS: &str = "filters.json";
const LAST_SEARCH: &str = "last_search.json";

#[derive(Debug, Clone)]
pub enum Status {
    Waiting,
    Loading,
    Ok { count: usize, took: Duration },
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Browse,
    /// Typing the quick `/` filter.
    Text,
    Filters,
    Search,
    Help,
}

/// What the event loop has to do after a key press.
#[derive(Debug)]
pub enum Action {
    None,
    Quit,
    /// Start a new search (also used for refresh).
    Search(Query),
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct LastSearch {
    pub profession: Option<String>,
    pub keywords: Vec<String>,
}

impl LastSearch {
    pub fn to_query(&self, pages: u32) -> Option<Query> {
        let profession = self.profession.as_deref().and_then(professions::find);
        if profession.is_none() && self.keywords.is_empty() {
            return None;
        }
        Some(Query {
            profession,
            keywords: self.keywords.clone(),
            pages,
            flexible: false,
        })
    }
}

/// One line of the filter panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Row {
    Heading(&'static str),
    Employment(Employment),
    Seniority(Seniority),
    Age,
    Remote,
    Salary,
    Starred,
    HideOpened,
    Military,
    Location,
    Exclude,
    Source(usize),
    Reset,
}

#[derive(Default)]
pub struct Panel {
    pub cursor: usize,
    pub editing: bool,
    pub list: ListState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Profession,
    Keywords,
}

pub struct SearchForm {
    pub focus: Focus,
    /// Type-to-filter text for the profession list.
    pub typed: String,
    pub cursor: usize,
    /// Comma-separated extra keywords.
    pub keywords: String,
    pub list: ListState,
}

impl SearchForm {
    fn new(current: Option<&Query>) -> Self {
        let mut form = Self {
            focus: Focus::Profession,
            typed: String::new(),
            cursor: 0,
            keywords: current.map(|q| q.keywords.join(", ")).unwrap_or_default(),
            list: ListState::default(),
        };
        if let Some(p) = current.and_then(|q| q.profession) {
            form.cursor = form
                .options()
                .iter()
                .position(|o| o.is_some_and(|o| o.id == p.id))
                .unwrap_or(0);
        }
        form
    }

    /// `None` is the "any profession" entry, shown while nothing is typed.
    pub fn options(&self) -> Vec<Option<&'static Profession>> {
        let t = self.typed.to_lowercase();
        let mut out = Vec::new();
        if t.is_empty() {
            out.push(None);
        }
        out.extend(
            professions::ALL
                .iter()
                .filter(|p| {
                    t.is_empty()
                        || p.name.to_lowercase().contains(&t)
                        || p.id.contains(&t)
                        || p.group.to_lowercase().contains(&t)
                })
                .map(Some),
        );
        out
    }

    fn to_query(&self, pages: u32) -> Query {
        let options = self.options();
        let mut keywords: Vec<String> = self
            .keywords
            .split(',')
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty())
            .collect();
        let profession = match options.get(self.cursor) {
            Some(p) => *p,
            None => {
                // Typed something that is not in the catalogue: search it as text.
                let t = self.typed.trim();
                if !t.is_empty() {
                    keywords.insert(0, t.to_string());
                }
                None
            }
        };
        Query {
            profession,
            keywords,
            pages,
            flexible: false,
        }
    }
}

pub struct App {
    pub jobs: Vec<Job>,
    /// `jobs[i].haystack()`, computed once.
    hay: Vec<String>,
    by_url: HashMap<String, usize>,
    /// Indices into `jobs` that pass the filters, newest first.
    pub view: Vec<usize>,
    pub list: ListState,
    pub sources: Vec<(SourceInfo, Status)>,

    pub query: Option<Query>,
    pub pages: u32,
    generation: u64,

    pub filters: Filters,
    /// `--exclude` from the command line; not shown in the panel.
    pub extra_exclude: Option<Regex>,
    pub starred: HashSet<String>,
    pub opened: HashSet<String>,
    store: Store,

    pub mode: Mode,
    pub panel: Panel,
    pub form: SearchForm,
    pub detail_scroll: u16,
    /// Until the user moves, the cursor stays on the newest job while
    /// results stream in.
    cursor_moved: bool,
    pub flash: Option<String>,
}

impl App {
    pub fn new(sources: Vec<SourceInfo>, store: Store, pages: u32) -> Self {
        let starred: Vec<String> = store.load(STARRED);
        let opened: Vec<String> = store.load(OPENED);
        Self {
            jobs: Vec::new(),
            hay: Vec::new(),
            by_url: HashMap::new(),
            view: Vec::new(),
            list: ListState::default(),
            sources: sources.into_iter().map(|s| (s, Status::Waiting)).collect(),
            query: None,
            pages,
            generation: 0,
            filters: store.load(FILTERS),
            extra_exclude: None,
            starred: starred.into_iter().collect(),
            opened: opened.into_iter().collect(),
            store,
            mode: Mode::Browse,
            panel: Panel::default(),
            form: SearchForm::new(None),
            detail_scroll: 0,
            cursor_moved: false,
            flash: None,
        }
    }

    pub fn last_search(&self) -> Option<Query> {
        self.store
            .load::<LastSearch>(LAST_SEARCH)
            .to_query(self.pages)
    }

    pub fn open_search_dialog(&mut self) {
        self.form = SearchForm::new(self.query.as_ref());
        self.mode = Mode::Search;
    }

    /// Reset results for a new search and return its generation; the
    /// caller spawns the fetch with it.
    pub fn start_search(&mut self, query: Query) -> u64 {
        self.generation += 1;
        self.jobs.clear();
        self.hay.clear();
        self.by_url.clear();
        // `view` holds indices into the old `jobs`; drop them before
        // anything (refilter → selected) can index with them.
        self.view.clear();
        self.list.select(None);
        self.cursor_moved = false;
        self.detail_scroll = 0;
        for s in &mut self.sources {
            s.1 = Status::Waiting;
        }
        let last = LastSearch {
            profession: query.profession.map(|p| p.id.to_string()),
            keywords: query.keywords.clone(),
        };
        self.persist(LAST_SEARCH, &last);
        self.query = Some(query);
        self.refilter();
        self.generation
    }

    pub fn handle(&mut self, event: Event) {
        if event.generation != self.generation {
            return; // result of a search the user already replaced
        }
        match event.kind {
            Kind::Started => self.set_status(event.source, Status::Loading),
            Kind::Failed(e) => self.set_status(event.source, Status::Failed(e)),
            Kind::Done { jobs, took } => {
                let count = jobs.len();
                for job in jobs {
                    self.insert(job);
                }
                self.set_status(event.source, Status::Ok { count, took });
                self.refilter();
            }
        }
    }

    /// Keep the first copy of a URL; the same job often comes back for
    /// several searches.
    fn insert(&mut self, mut job: Job) {
        if self.by_url.contains_key(&job.url) {
            return;
        }
        if job.seniority == Seniority::Unknown {
            job.seniority = util::sniff_seniority(&job.title);
        }
        self.by_url.insert(job.url.clone(), self.jobs.len());
        self.hay.push(job.haystack());
        self.jobs.push(job);
    }

    fn set_status(&mut self, id: &str, status: Status) {
        if let Some(s) = self.sources.iter_mut().find(|(i, _)| i.id == id) {
            s.1 = status;
        }
    }

    pub fn loading(&self) -> bool {
        self.query.is_some()
            && self
                .sources
                .iter()
                .any(|(_, s)| matches!(s, Status::Waiting | Status::Loading))
    }

    /// Recompute `view`, keeping the selected job selected if it survives.
    pub fn refilter(&mut self) {
        let keep = self
            .selected()
            .filter(|_| self.cursor_moved)
            .map(|j| j.url.clone());
        let marks = Marks {
            starred: &self.starred,
            opened: &self.opened,
        };
        let now = Utc::now();
        let mut view: Vec<usize> = (0..self.jobs.len())
            .filter(|&i| {
                self.filters
                    .matches(&self.jobs[i], &self.hay[i], &marks, now)
                    && !self
                        .extra_exclude
                        .as_ref()
                        .is_some_and(|re| re.is_match(&self.hay[i]))
            })
            .collect();
        view.sort_by(|a, b| self.jobs[*b].posted.cmp(&self.jobs[*a].posted));
        self.view = view;

        let pos = keep
            .and_then(|u| self.view.iter().position(|i| self.jobs[*i].url == u))
            .unwrap_or(0);
        self.list.select(if self.view.is_empty() {
            None
        } else {
            Some(pos)
        });
    }

    pub fn selected(&self) -> Option<&Job> {
        self.list
            .selected()
            .and_then(|i| self.view.get(i))
            .and_then(|i| self.jobs.get(*i))
    }

    /// Filter rows in display order.
    pub fn rows(&self) -> Vec<Row> {
        let mut rows = vec![Row::Heading("Employment")];
        rows.extend(Employment::ALL.map(Row::Employment));
        rows.push(Row::Heading("Seniority"));
        rows.extend(Seniority::ALL.map(Row::Seniority));
        rows.extend([
            Row::Heading("Posted"),
            Row::Age,
            Row::Heading("Only"),
            Row::Remote,
            Row::Salary,
            Row::Starred,
            Row::Heading("Hide"),
            Row::Military,
            Row::HideOpened,
            Row::Heading("Text"),
            Row::Location,
            Row::Exclude,
            Row::Heading("Sources"),
        ]);
        rows.extend((0..self.sources.len()).map(Row::Source));
        rows.push(Row::Heading(""));
        rows.push(Row::Reset);
        rows
    }

    /// Jobs among the current results with this property, for the counts
    /// next to each filter.
    pub fn count(&self, row: Row) -> Option<usize> {
        let n = |f: &dyn Fn(&Job) -> bool| Some(self.jobs.iter().filter(|j| f(j)).count());
        match row {
            Row::Employment(e) => n(&|j| j.employment == e),
            Row::Seniority(s) => n(&|j| j.seniority == s),
            Row::Source(i) => n(&|j| j.source == self.sources[i].0.id),
            Row::Remote => n(&|j| j.remote),
            Row::Salary => n(&|j| j.salary.is_some()),
            Row::Starred => n(&|j| self.starred.contains(&j.url)),
            Row::HideOpened => n(&|j| self.opened.contains(&j.url)),
            _ => None,
        }
    }

    // ---- key handling -------------------------------------------------

    pub fn on_key(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return Action::Quit;
        }
        self.flash = None;
        let action = self.dispatch(key);
        if let Action::None = action {
            // Switching between "everything" and "only part-time/contract"
            // changes what the boards should be asked for: search again.
            if let Some(q) = self.query.as_ref()
                && q.flexible != self.filters.wants_flexible()
            {
                let mut q = q.clone();
                q.flexible = self.filters.wants_flexible();
                self.flash = Some(if q.flexible {
                    "asking the boards for part-time and contract jobs…".into()
                } else {
                    "searching all employment types again…".into()
                });
                return Action::Search(q);
            }
        }
        action
    }

    /// The query a new search should run with, given the current filters.
    pub fn with_filters(&self, mut q: Query) -> Query {
        q.flexible = self.filters.wants_flexible();
        q
    }

    fn dispatch(&mut self, key: KeyEvent) -> Action {
        match self.mode {
            Mode::Browse => self.key_browse(key.code),
            Mode::Text => {
                self.key_text(key.code);
                Action::None
            }
            Mode::Filters => {
                self.key_filters(key.code);
                Action::None
            }
            Mode::Search => self.key_search(key),
            Mode::Help => {
                self.mode = Mode::Browse;
                Action::None
            }
        }
    }

    fn key_browse(&mut self, code: KeyCode) -> Action {
        match code {
            KeyCode::Char('q') => return Action::Quit,
            KeyCode::Esc => {
                if !self.filters.text.is_empty() {
                    self.filters.text.clear();
                    self.refilter();
                }
            }
            KeyCode::Char('j') | KeyCode::Down => self.move_by(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_by(-1),
            KeyCode::PageDown => self.move_by(10),
            KeyCode::PageUp => self.move_by(-10),
            KeyCode::Char('g') | KeyCode::Home => self.move_by(isize::MIN / 2),
            KeyCode::Char('G') | KeyCode::End => self.move_by(isize::MAX / 2),
            KeyCode::Char('J') => self.detail_scroll = self.detail_scroll.saturating_add(3),
            KeyCode::Char('K') => self.detail_scroll = self.detail_scroll.saturating_sub(3),
            KeyCode::Char('/') => self.mode = Mode::Text,
            KeyCode::Char('f') => {
                self.mode = Mode::Filters;
                self.panel.editing = false;
                self.snap_panel_cursor(1);
            }
            KeyCode::Char('n') => self.open_search_dialog(),
            KeyCode::Char('p') => self.change(|f| f.toggle_flexible()),
            KeyCode::Char('r') => self.change(|f| f.remote_only = !f.remote_only),
            KeyCode::Char('$') => self.change(|f| f.with_salary = !f.with_salary),
            KeyCode::Char('*') => self.change(|f| f.starred_only = !f.starred_only),
            KeyCode::Char('h') => self.change(|f| f.hide_opened = !f.hide_opened),
            KeyCode::Char('m') => self.change(|f| f.hide_military = !f.hide_military),
            KeyCode::Char('a') => self.change(|f| f.max_age = f.max_age.step(true)),
            KeyCode::Char('s') => self.cycle_source(),
            KeyCode::Char('x') => self.reset_filters(),
            KeyCode::Char(' ') => self.toggle_star(),
            KeyCode::Char('o') | KeyCode::Enter => self.open_selected(),
            KeyCode::Char('R') | KeyCode::F(5) => {
                if let Some(q) = self.query.clone() {
                    return Action::Search(q);
                }
            }
            KeyCode::Char('?') => self.mode = Mode::Help,
            _ => {}
        }
        Action::None
    }

    fn key_text(&mut self, code: KeyCode) {
        match code {
            KeyCode::Enter => self.mode = Mode::Browse,
            KeyCode::Esc => {
                self.filters.text.clear();
                self.mode = Mode::Browse;
            }
            KeyCode::Backspace => {
                self.filters.text.pop();
            }
            KeyCode::Char(c) => self.filters.text.push(c),
            _ => return,
        }
        self.refilter();
    }

    fn key_filters(&mut self, code: KeyCode) {
        let rows = self.rows();
        let row = rows.get(self.panel.cursor).copied();
        if self.panel.editing {
            let field = match row {
                Some(Row::Location) => &mut self.filters.location,
                Some(Row::Exclude) => &mut self.filters.exclude,
                _ => {
                    self.panel.editing = false;
                    return;
                }
            };
            match code {
                KeyCode::Enter | KeyCode::Esc | KeyCode::Tab => self.panel.editing = false,
                KeyCode::Backspace => {
                    field.pop();
                }
                KeyCode::Char(c) => field.push(c),
                _ => return,
            }
            self.change(|_| {});
            return;
        }
        match code {
            KeyCode::Esc | KeyCode::Char('f') | KeyCode::Char('q') => self.mode = Mode::Browse,
            KeyCode::Char('j') | KeyCode::Down | KeyCode::Tab => self.step_panel(1),
            KeyCode::Char('k') | KeyCode::Up | KeyCode::BackTab => self.step_panel(-1),
            KeyCode::Char('g') | KeyCode::Home => {
                self.panel.cursor = 0;
                self.snap_panel_cursor(1);
            }
            KeyCode::Char('G') | KeyCode::End => {
                self.panel.cursor = rows.len() - 1;
                self.snap_panel_cursor(-1);
            }
            KeyCode::Char(' ') | KeyCode::Enter => {
                if let Some(r) = row {
                    self.activate(r);
                }
            }
            KeyCode::Left | KeyCode::Char('h') if row == Some(Row::Age) => {
                self.change(|f| f.max_age = f.max_age.step(false))
            }
            KeyCode::Right | KeyCode::Char('l') if row == Some(Row::Age) => {
                self.change(|f| f.max_age = f.max_age.step(true))
            }
            KeyCode::Char('o') => {
                if let Some(r) = row {
                    self.solo(r);
                }
            }
            KeyCode::Char('a') => {
                if let Some(r) = row {
                    self.all_in_group(r);
                }
            }
            KeyCode::Char('x') => self.reset_filters(),
            KeyCode::Char('?') => self.mode = Mode::Help,
            _ => {}
        }
    }

    fn key_search(&mut self, key: KeyEvent) -> Action {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let last = self.form.options().len().saturating_sub(1);
        match key.code {
            KeyCode::Esc => self.mode = Mode::Browse,
            KeyCode::Tab | KeyCode::BackTab => {
                self.form.focus = match self.form.focus {
                    Focus::Profession => Focus::Keywords,
                    Focus::Keywords => Focus::Profession,
                }
            }
            KeyCode::Enter => {
                self.mode = Mode::Browse;
                return Action::Search(self.with_filters(self.form.to_query(self.pages)));
            }
            KeyCode::Down => self.form.cursor = (self.form.cursor + 1).min(last),
            KeyCode::Char('n') if ctrl => self.form.cursor = (self.form.cursor + 1).min(last),
            KeyCode::Up => self.form.cursor = self.form.cursor.saturating_sub(1),
            KeyCode::Char('p') if ctrl => self.form.cursor = self.form.cursor.saturating_sub(1),
            KeyCode::PageDown => self.form.cursor = (self.form.cursor + 10).min(last),
            KeyCode::PageUp => self.form.cursor = self.form.cursor.saturating_sub(10),
            KeyCode::Backspace => match self.form.focus {
                Focus::Profession => {
                    self.form.typed.pop();
                    self.form.cursor = 0;
                }
                Focus::Keywords => {
                    self.form.keywords.pop();
                }
            },
            KeyCode::Char(c) => match self.form.focus {
                Focus::Profession => {
                    self.form.typed.push(c);
                    self.form.cursor = 0;
                }
                Focus::Keywords => self.form.keywords.push(c),
            },
            _ => {}
        }
        Action::None
    }

    // ---- filter helpers -----------------------------------------------

    /// Apply a change to the filters, refilter and save.
    fn change(&mut self, f: impl FnOnce(&mut Filters)) {
        f(&mut self.filters);
        self.refilter();
        let filters = self.filters.clone();
        self.persist(FILTERS, &filters);
    }

    fn reset_filters(&mut self) {
        let text = std::mem::take(&mut self.filters.text);
        self.change(|f| {
            *f = Filters {
                text,
                ..Filters::default()
            }
        });
        self.flash = Some("filters reset".into());
    }

    fn activate(&mut self, row: Row) {
        match row {
            Row::Heading(_) => {}
            Row::Employment(e) => self.change(|f| toggle(&mut f.hidden_employment, e)),
            Row::Seniority(s) => self.change(|f| toggle(&mut f.hidden_seniority, s)),
            Row::Source(i) => {
                let id = self.sources[i].0.id.to_string();
                self.change(|f| toggle(&mut f.hidden_sources, id))
            }
            Row::Age => self.change(|f| f.max_age = f.max_age.step(true)),
            Row::Remote => self.change(|f| f.remote_only = !f.remote_only),
            Row::Salary => self.change(|f| f.with_salary = !f.with_salary),
            Row::Starred => self.change(|f| f.starred_only = !f.starred_only),
            Row::HideOpened => self.change(|f| f.hide_opened = !f.hide_opened),
            Row::Military => self.change(|f| f.hide_military = !f.hide_military),
            Row::Location | Row::Exclude => self.panel.editing = true,
            Row::Reset => self.reset_filters(),
        }
    }

    /// `o` in the panel: show only this value of its group.
    fn solo(&mut self, row: Row) {
        match row {
            Row::Employment(e) => self.change(|f| {
                f.hidden_employment = Employment::ALL.into_iter().filter(|x| *x != e).collect()
            }),
            Row::Seniority(s) => self.change(|f| {
                f.hidden_seniority = Seniority::ALL.into_iter().filter(|x| *x != s).collect()
            }),
            Row::Source(i) => {
                let keep = self.sources[i].0.id;
                let hidden = self
                    .sources
                    .iter()
                    .map(|s| s.0.id)
                    .filter(|id| *id != keep)
                    .map(str::to_string)
                    .collect();
                self.change(|f| f.hidden_sources = hidden)
            }
            _ => {}
        }
    }

    /// `a` in the panel: switch the whole group back on.
    fn all_in_group(&mut self, row: Row) {
        match row {
            Row::Employment(_) => self.change(|f| f.hidden_employment.clear()),
            Row::Seniority(_) => self.change(|f| f.hidden_seniority.clear()),
            Row::Source(_) => self.change(|f| f.hidden_sources.clear()),
            _ => {}
        }
    }

    /// `s`: all sources → only the first → only the second → … → all.
    fn cycle_source(&mut self) {
        let ids: Vec<&str> = self.sources.iter().map(|s| s.0.id).collect();
        let visible: Vec<usize> = (0..ids.len())
            .filter(|i| !self.filters.hidden_sources.contains(ids[*i]))
            .collect();
        let next = match visible.as_slice() {
            _ if self.filters.hidden_sources.is_empty() => Some(0),
            [only] if only + 1 < ids.len() => Some(only + 1),
            _ => None,
        };
        match next {
            Some(i) => self.solo(Row::Source(i)),
            None => self.change(|f| f.hidden_sources.clear()),
        }
    }

    fn step_panel(&mut self, dir: isize) {
        let len = self.rows().len() as isize;
        let next = (self.panel.cursor as isize + dir).clamp(0, len - 1);
        self.panel.cursor = next as usize;
        self.snap_panel_cursor(dir);
    }

    /// Move off headings in direction `dir` (or back, at the ends).
    fn snap_panel_cursor(&mut self, dir: isize) {
        let rows = self.rows();
        let selectable = |i: usize| !matches!(rows.get(i), Some(Row::Heading(_)) | None);
        let mut i = self.panel.cursor.min(rows.len() - 1);
        while !selectable(i) {
            let n = i as isize + dir;
            if n < 0 || n >= rows.len() as isize {
                break;
            }
            i = n as usize;
        }
        while !selectable(i) && i > 0 {
            i -= 1;
        }
        self.panel.cursor = i;
    }

    // ---- browse helpers -----------------------------------------------

    fn move_by(&mut self, delta: isize) {
        if self.view.is_empty() {
            return;
        }
        self.cursor_moved = true;
        let cur = self.list.selected().unwrap_or(0) as isize;
        let next = (cur + delta).clamp(0, self.view.len() as isize - 1) as usize;
        if Some(next) != self.list.selected() {
            self.list.select(Some(next));
            self.detail_scroll = 0;
        }
    }

    fn toggle_star(&mut self) {
        let Some(url) = self.selected().map(|j| j.url.clone()) else {
            return;
        };
        if !self.starred.remove(&url) {
            self.starred.insert(url);
        }
        let list = sorted(&self.starred);
        self.persist(STARRED, &list);
        if self.filters.starred_only {
            self.refilter();
        }
    }

    fn open_selected(&mut self) {
        let Some(url) = self.selected().map(|j| j.url.clone()) else {
            return;
        };
        self.flash = Some(match open::that_detached(&url) {
            Ok(()) => format!("opened {url}"),
            Err(e) => format!("could not open browser: {e}"),
        });
        if self.opened.insert(url) {
            let list = sorted(&self.opened);
            self.persist(OPENED, &list);
        }
    }

    fn persist<T: Serialize + ?Sized>(&mut self, name: &str, value: &T) {
        if let Err(e) = self.store.save(name, value) {
            self.flash = Some(format!("could not save {name}: {e}"));
        }
    }
}

fn toggle<T: Ord>(set: &mut BTreeSet<T>, value: T) {
    if !set.remove(&value) {
        set.insert(value);
    }
}

fn sorted(set: &HashSet<String>) -> Vec<String> {
    let mut v: Vec<String> = set.iter().cloned().collect();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::{KeyEventKind, KeyEventState};

    use super::*;

    fn info(id: &'static str) -> SourceInfo {
        SourceInfo {
            id,
            name: id,
            homepage: "",
            coverage: "",
        }
    }

    fn job(source: &str, url: &str, title: &str, emp: Employment) -> Job {
        let mut j = Job::new(source, url, title, url);
        j.employment = emp;
        j
    }

    fn key(app: &mut App, code: KeyCode) -> Action {
        app.on_key(KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
            state: KeyEventState::NONE,
        })
    }

    fn app_with_jobs() -> App {
        let mut app = App::new(vec![info("a"), info("b")], Store::none(), 1);
        let generation = app.start_search(Query {
            profession: None,
            keywords: vec!["x".into()],
            pages: 1,
            flexible: false,
        });
        app.handle(Event {
            generation,
            source: "a",
            kind: Kind::Done {
                jobs: vec![
                    job("a", "u1", "Senior Linux admin", Employment::PartTime),
                    job("a", "u2", "Kubernetes SRE", Employment::FullTime),
                ],
                took: Duration::ZERO,
            },
        });
        app.handle(Event {
            generation,
            source: "b",
            kind: Kind::Done {
                jobs: vec![job("b", "u1", "dupe", Employment::Unknown)],
                took: Duration::ZERO,
            },
        });
        app
    }

    #[test]
    fn dedupes_and_guesses_seniority() {
        let app = app_with_jobs();
        assert_eq!(app.jobs.len(), 2);
        assert!(!app.loading());
        assert_eq!(app.jobs[0].seniority, Seniority::Senior);
    }

    #[test]
    fn new_search_after_moving_does_not_panic() {
        // Regression: cursor on job #2 of the old results, then a new
        // search cleared `jobs` while `view` still pointed into it.
        let mut app = app_with_jobs();
        key(&mut app, KeyCode::Down);
        assert_eq!(app.list.selected(), Some(1));
        key(&mut app, KeyCode::Char('n'));
        for c in "pyth".chars() {
            key(&mut app, KeyCode::Char(c));
        }
        let Action::Search(q) = key(&mut app, KeyCode::Enter) else {
            panic!("expected a search")
        };
        app.start_search(q);
        assert!(app.view.is_empty());
        assert!(app.selected().is_none());
    }

    #[test]
    fn part_time_filter_requeries_boards() {
        let mut app = app_with_jobs();
        let Action::Search(q) = key(&mut app, KeyCode::Char('p')) else {
            panic!("expected a new search")
        };
        assert!(q.flexible);
        app.start_search(q);
        // Same filter state: no new search on unrelated keys.
        assert!(matches!(key(&mut app, KeyCode::Char('r')), Action::None));
        let Action::Search(q) = key(&mut app, KeyCode::Char('p')) else {
            panic!("expected a new search")
        };
        assert!(!q.flexible);
    }

    #[test]
    fn stale_generation_is_ignored() {
        let mut app = app_with_jobs();
        app.handle(Event {
            generation: 0,
            source: "a",
            kind: Kind::Done {
                jobs: vec![job("a", "old", "old", Employment::Unknown)],
                took: Duration::ZERO,
            },
        });
        assert_eq!(app.jobs.len(), 2);
    }

    #[test]
    fn panel_toggles_and_solo() {
        let mut app = app_with_jobs();
        key(&mut app, KeyCode::Char('f'));
        assert_eq!(app.mode, Mode::Filters);
        // Cursor lands on the first row: full-time. Space hides it.
        assert_eq!(
            app.rows()[app.panel.cursor],
            Row::Employment(Employment::FullTime)
        );
        key(&mut app, KeyCode::Char(' '));
        assert_eq!(app.view.len(), 1);
        // `o` on part-time shows only part-time; `a` turns the group back on.
        key(&mut app, KeyCode::Down);
        key(&mut app, KeyCode::Char('o'));
        assert_eq!(
            app.filters.hidden_employment.len(),
            Employment::ALL.len() - 1
        );
        key(&mut app, KeyCode::Char('a'));
        assert!(app.filters.hidden_employment.is_empty());
        assert_eq!(app.view.len(), 2);
    }

    #[test]
    fn text_fields_in_panel() {
        let mut app = app_with_jobs();
        key(&mut app, KeyCode::Char('f'));
        app.panel.cursor = app.rows().iter().position(|r| *r == Row::Exclude).unwrap();
        key(&mut app, KeyCode::Enter);
        assert!(app.panel.editing);
        for c in "kubernetes".chars() {
            key(&mut app, KeyCode::Char(c));
        }
        key(&mut app, KeyCode::Enter);
        assert!(!app.panel.editing);
        assert_eq!(app.view.len(), 1);
    }

    #[test]
    fn source_cycle_wraps() {
        let mut app = app_with_jobs();
        key(&mut app, KeyCode::Char('s'));
        assert!(app.view.iter().all(|&i| app.jobs[i].source == "a"));
        key(&mut app, KeyCode::Char('s'));
        assert!(app.view.is_empty()); // "b" only had a duplicate
        key(&mut app, KeyCode::Char('s'));
        assert!(app.filters.hidden_sources.is_empty());
    }

    #[test]
    fn search_dialog_builds_query() {
        let mut app = app_with_jobs();
        key(&mut app, KeyCode::Char('n'));
        for c in "pyth".chars() {
            key(&mut app, KeyCode::Char(c));
        }
        key(&mut app, KeyCode::Tab);
        // Keywords field was prefilled from the current query ("x").
        key(&mut app, KeyCode::Backspace);
        for c in "django, fastapi".chars() {
            key(&mut app, KeyCode::Char(c));
        }
        let Action::Search(q) = key(&mut app, KeyCode::Enter) else {
            panic!("expected a search")
        };
        assert_eq!(q.profession.map(|p| p.id), Some("python"));
        assert_eq!(q.keywords, ["django", "fastapi"]);
    }

    #[test]
    fn unknown_typed_profession_becomes_keyword() {
        let mut app = app_with_jobs();
        key(&mut app, KeyCode::Char('n'));
        for c in "zig".chars() {
            key(&mut app, KeyCode::Char(c));
        }
        let Action::Search(q) = key(&mut app, KeyCode::Enter) else {
            panic!()
        };
        assert!(q.profession.is_none());
        assert_eq!(q.keywords[0], "zig");
    }
}
