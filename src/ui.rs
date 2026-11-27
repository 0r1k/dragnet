//! Rendering only. No state changes happen here except the scroll offsets
//! ratatui keeps in `ListState`.

use ratatui::Frame;
use ratatui::layout::{Constraint, Flex, Layout, Margin, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, BorderType, Clear, List, ListItem, Paragraph, Wrap};

use crate::app::{App, Focus, Mode, Row, Status};
use crate::model::Job;
use crate::util;

const PALETTE: [Color; 8] = [
    Color::Cyan,
    Color::Yellow,
    Color::Magenta,
    Color::Green,
    Color::LightBlue,
    Color::LightRed,
    Color::LightGreen,
    Color::LightMagenta,
];

/// Stable colour per source id, so a source keeps its colour as others are added.
fn source_color(id: &str) -> Color {
    let h = id
        .bytes()
        .fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    PALETTE[h as usize % PALETTE.len()]
}

fn panel(title: &str, focused: bool) -> Block<'_> {
    let b = Block::bordered()
        .border_type(BorderType::Rounded)
        .title(title);
    if focused {
        b.border_style(Style::new().yellow())
    } else {
        b
    }
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let [header, body, status] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(5),
        Constraint::Length(1),
    ])
    .areas(f.area());
    let [list_area, side_area] =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(body);

    draw_header(f, app, header);
    draw_list(f, app, list_area);
    if app.mode == Mode::Filters {
        draw_filters(f, app, side_area);
    } else {
        draw_detail(f, app, side_area);
    }
    draw_status(f, app, status);
    match app.mode {
        Mode::Search => draw_search(f, app),
        Mode::Help => draw_help(f),
        _ => {}
    }
}

fn draw_header(f: &mut Frame, app: &App, area: Rect) {
    let mut spans = vec![
        Span::styled(" dragnet ", Style::new().black().on_cyan().bold()),
        Span::raw(" "),
        Span::styled(
            app.query
                .as_ref()
                .map(|q| q.describe())
                .unwrap_or_else(|| "no search yet".into()),
            Style::new().bold(),
        ),
        Span::styled(
            format!("  {}/{}", app.view.len(), app.jobs.len()),
            Style::new().dark_gray(),
        ),
    ];
    for chip in app.filters.summary() {
        spans.push(Span::raw(" "));
        spans.push(Span::styled(
            format!(" {chip} "),
            Style::new().black().on_green(),
        ));
    }
    if app.mode == Mode::Text {
        spans.push(Span::styled(
            format!("  /{}▏", app.filters.text),
            Style::new().yellow().bold(),
        ));
    } else if !app.filters.text.is_empty() {
        spans.push(Span::styled(
            format!("  /{}", app.filters.text),
            Style::new().yellow(),
        ));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_list(f: &mut Frame, app: &mut App, area: Rect) {
    let items: Vec<ListItem> = app
        .view
        .iter()
        .map(|&i| {
            let j = &app.jobs[i];
            let opened = app.opened.contains(&j.url);
            let star = if app.starred.contains(&j.url) {
                "★ "
            } else {
                "  "
            };
            let title_style = if opened {
                Style::new().gray()
            } else {
                Style::new().bold()
            };
            let mut spans = vec![
                Span::styled(star, Style::new().yellow()),
                Span::styled(
                    format!("{:>3} ", util::age(j.posted)),
                    Style::new().dark_gray(),
                ),
                Span::styled("▍", Style::new().fg(source_color(&j.source))),
                Span::styled(j.title.clone(), title_style),
            ];
            if j.employment.is_flexible() {
                spans.push(Span::styled(
                    format!(" {}", j.employment.label()),
                    Style::new().green(),
                ));
            }
            if j.salary.is_some() {
                spans.push(Span::styled(" $", Style::new().yellow()));
            }
            if !j.company.is_empty() {
                spans.push(Span::styled(
                    format!(" · {}", j.company),
                    Style::new().dark_gray(),
                ));
            }
            ListItem::new(Line::from(spans))
        })
        .collect();

    let title = if app.loading() {
        " Jobs (loading…) "
    } else {
        " Jobs "
    };
    let empty = items.is_empty();
    let list = List::new(items)
        .block(panel(title, app.mode == Mode::Browse))
        .highlight_style(
            Style::new()
                .bg(Color::DarkGray)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶");
    f.render_stateful_widget(list, area, &mut app.list);

    if empty {
        let msg = if app.query.is_none() {
            "Press n to choose a profession and search."
        } else if app.loading() {
            "Fetching…"
        } else if app.jobs.is_empty() {
            "No jobs. Check the status line for errors, or press R to retry."
        } else {
            "Nothing matches the filters. Press f to adjust them or x to reset."
        };
        let inner = area.inner(Margin::new(2, 2));
        f.render_widget(
            Paragraph::new(msg).dark_gray().wrap(Wrap { trim: true }),
            inner,
        );
    }
}

fn draw_detail(f: &mut Frame, app: &App, area: Rect) {
    let block = panel(" Details ", false)
        .title_bottom(Line::from(" o open · space star · J/K scroll ").right_aligned());
    let Some(job) = app.selected() else {
        f.render_widget(block, area);
        return;
    };
    let text = detail_text(
        job,
        app.starred.contains(&job.url),
        app.opened.contains(&job.url),
    );
    f.render_widget(
        Paragraph::new(text)
            .block(block)
            .wrap(Wrap { trim: false })
            .scroll((app.detail_scroll, 0)),
        area,
    );
}

fn detail_text(job: &Job, starred: bool, opened: bool) -> Text<'static> {
    let field = |k: &'static str, v: String| {
        Line::from(vec![
            Span::styled(format!("{k:>10}  "), Style::new().dark_gray()),
            Span::raw(v),
        ])
    };
    let mut lines = vec![
        Line::from(Span::styled(
            format!("{}{}", if starred { "★ " } else { "" }, job.title),
            Style::new().bold().fg(Color::White),
        )),
        Line::raw(""),
    ];
    if !job.company.is_empty() {
        lines.push(field("company", job.company.clone()));
    }
    let mut loc = job.location.clone();
    if job.remote && !loc.to_lowercase().contains("remote") {
        loc = if loc.is_empty() {
            "remote".into()
        } else {
            format!("{loc} (remote)")
        };
    }
    if !loc.is_empty() {
        lines.push(field("location", loc));
    }
    lines.push(field("type", job.employment.label().to_string()));
    lines.push(field("level", job.seniority.label().to_string()));
    if let Some(s) = &job.salary {
        lines.push(field("salary", s.clone()));
    }
    if let Some(p) = job.posted {
        lines.push(field(
            "posted",
            format!("{} ({} ago)", p.format("%Y-%m-%d"), util::age(Some(p))),
        ));
    }
    lines.push(Line::from(vec![
        Span::styled(format!("{:>10}  ", "source"), Style::new().dark_gray()),
        Span::styled(
            job.source.clone(),
            Style::new().fg(source_color(&job.source)),
        ),
        Span::styled(
            if opened { "  (opened before)" } else { "" },
            Style::new().dark_gray(),
        ),
    ]));
    lines.push(field("url", job.url.clone()).underlined());
    if !job.tags.is_empty() {
        lines.push(field("tags", job.tags.join(", ")));
    }
    lines.push(Line::raw(""));
    lines.extend(job.description.lines().map(|l| Line::raw(l.to_string())));
    Text::from(lines)
}

fn draw_filters(f: &mut Frame, app: &mut App, area: Rect) {
    let rows = app.rows();
    let items: Vec<ListItem> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| ListItem::new(filter_line(app, *row, i == app.panel.cursor)))
        .collect();
    let hint = if app.panel.editing {
        " type · Enter done "
    } else {
        " space toggle · o only · a all · ←→ change · x reset · f close "
    };
    let list = List::new(items)
        .block(panel(" Filters ", true).title_bottom(Line::from(hint).right_aligned()))
        .highlight_style(Style::new().bg(Color::DarkGray));
    app.panel.list.select(Some(app.panel.cursor));
    f.render_stateful_widget(list, area, &mut app.panel.list);
}

fn filter_line(app: &App, row: Row, selected: bool) -> Line<'static> {
    let fl = &app.filters;
    let check = |on: bool| {
        if on {
            Span::styled("  [x] ", Style::new().green())
        } else {
            Span::styled("  [ ] ", Style::new().dark_gray())
        }
    };
    let count = |n: Option<usize>| {
        Span::styled(
            n.map(|n| format!("{n:>5}")).unwrap_or_default(),
            Style::new().dark_gray(),
        )
    };
    let label = |s: &str, on: bool| {
        let st = if on {
            Style::new()
        } else {
            Style::new().dark_gray()
        };
        Span::styled(format!("{s:<24}"), st)
    };
    let text_field = |name: &str, value: &str, placeholder: &str| {
        let editing = selected && app.panel.editing;
        let shown = if value.is_empty() && !editing {
            Span::styled(placeholder.to_string(), Style::new().dark_gray())
        } else {
            Span::styled(
                format!("{value}{}", if editing { "▏" } else { "" }),
                if editing {
                    Style::new().yellow().bold()
                } else {
                    Style::new().yellow()
                },
            )
        };
        Line::from(vec![
            Span::styled(format!("  {name:<10}"), Style::new()),
            shown,
        ])
    };
    match row {
        Row::Heading("") => Line::raw(""),
        Row::Heading(h) => Line::from(Span::styled(format!(" {h}"), Style::new().cyan().bold())),
        Row::Employment(e) => {
            let on = !fl.hidden_employment.contains(&e);
            Line::from(vec![check(on), label(e.label(), on), count(app.count(row))])
        }
        Row::Seniority(s) => {
            let on = !fl.hidden_seniority.contains(&s);
            Line::from(vec![check(on), label(s.label(), on), count(app.count(row))])
        }
        Row::Source(i) => {
            let id = app.sources[i].0.id;
            let on = !fl.hidden_sources.contains(id);
            Line::from(vec![
                check(on),
                Span::styled("▍", Style::new().fg(source_color(id))),
                label(app.sources[i].0.name, on),
                count(app.count(row)),
            ])
        }
        Row::Age => Line::from(vec![
            Span::raw("  ‹ "),
            Span::styled(
                fl.max_age.label(),
                if fl.max_age == Default::default() {
                    Style::new()
                } else {
                    Style::new().green()
                },
            ),
            Span::raw(" ›"),
        ]),
        Row::Remote => Line::from(vec![
            check(fl.remote_only),
            label("remote", true),
            count(app.count(row)),
        ]),
        Row::Salary => Line::from(vec![
            check(fl.with_salary),
            label("salary is shown", true),
            count(app.count(row)),
        ]),
        Row::Starred => Line::from(vec![
            check(fl.starred_only),
            label("starred ★", true),
            count(app.count(row)),
        ]),
        Row::Military => Line::from(vec![
            check(fl.hide_military),
            label("military / defense", true),
        ]),
        Row::HideOpened => Line::from(vec![
            check(fl.hide_opened),
            label("already opened", true),
            count(app.count(row)),
        ]),
        Row::Location => text_field("location", &fl.location, "anywhere  (e.g. europe, poland)"),
        Row::Exclude => text_field("exclude", &fl.exclude, "nothing  (e.g. kubernetes, java)"),
        Row::Reset => Line::from(Span::styled(
            "  ↺ reset all filters",
            Style::new().light_red(),
        )),
    }
}

fn draw_search(f: &mut Frame, app: &mut App) {
    let h = f.area().height.saturating_sub(4).min(34);
    let area = centered(f.area(), 70, h);
    f.render_widget(Clear, area);
    let outer = panel(" New search ", true).title_bottom(
        Line::from(" Tab switch field · ↑↓ choose · Enter search · Esc cancel ").right_aligned(),
    );
    let inner = outer.inner(area);
    f.render_widget(outer, area);

    let [prof_input, prof_list, kw_input, help] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(3),
        Constraint::Length(3),
        Constraint::Length(1),
    ])
    .areas(inner);

    let form = &app.form;
    let on_prof = form.focus == Focus::Profession;
    let cursor = |on: bool| if on { "▏" } else { "" };
    let typed = if form.typed.is_empty() && !on_prof {
        Span::styled("type to filter", Style::new().dark_gray())
    } else {
        Span::raw(format!("{}{}", form.typed, cursor(on_prof)))
    };
    f.render_widget(
        Paragraph::new(Line::from(vec![Span::raw("› "), typed]))
            .block(panel(" Profession ", on_prof)),
        prof_input,
    );

    let options = form.options();
    let items: Vec<ListItem> = if options.is_empty() {
        vec![ListItem::new(Line::from(Span::styled(
            format!(
                "  not in the list: Enter searches \"{}\" as text",
                form.typed
            ),
            Style::new().dark_gray(),
        )))]
    } else {
        options
            .iter()
            .map(|o| match o {
                None => ListItem::new(Line::from(vec![
                    Span::raw(" Any profession"),
                    Span::styled(
                        "  (keywords only, or latest jobs)",
                        Style::new().dark_gray(),
                    ),
                ])),
                Some(p) => ListItem::new(Line::from(vec![
                    Span::raw(format!(" {:<30}", p.name)),
                    Span::styled(p.group, Style::new().dark_gray()),
                ])),
            })
            .collect()
    };
    let cursor_pos = if options.is_empty() {
        None
    } else {
        Some(form.cursor.min(options.len() - 1))
    };
    let list = List::new(items)
        .highlight_style(Style::new().bg(Color::DarkGray).bold())
        .highlight_symbol("▶");
    app.form.list.select(cursor_pos);
    f.render_stateful_widget(list, prof_list, &mut app.form.list);

    let form = &app.form;
    let on_kw = form.focus == Focus::Keywords;
    let kw = if form.keywords.is_empty() && !on_kw {
        Span::styled(
            "optional, comma-separated: django, fastapi",
            Style::new().dark_gray(),
        )
    } else {
        Span::raw(format!("{}{}", form.keywords, cursor(on_kw)))
    };
    f.render_widget(
        Paragraph::new(Line::from(vec![Span::raw("› "), kw])).block(panel(" Keywords ", on_kw)),
        kw_input,
    );
    f.render_widget(
        Paragraph::new(
            " Each keyword is searched separately, inside the profession on boards that have categories.",
        )
        .dark_gray(),
        help,
    );
}

fn draw_status(f: &mut Frame, app: &App, area: Rect) {
    if let Some(msg) = &app.flash {
        f.render_widget(Paragraph::new(msg.clone()).yellow(), area);
        return;
    }
    let mut spans = Vec::new();
    for (info, status) in &app.sources {
        let hidden = app.filters.hidden_sources.contains(info.id);
        let (mark, style) = match status {
            Status::Waiting => ("·".to_string(), Style::new().dark_gray()),
            Status::Loading => ("…".to_string(), Style::new().yellow()),
            Status::Ok { count, took } => (
                format!("{count} {:.0}s", took.as_secs_f32()),
                Style::new().green(),
            ),
            Status::Failed(_) => ("✗".to_string(), Style::new().red()),
        };
        let id_style = if hidden {
            Style::new().dark_gray().crossed_out()
        } else {
            Style::new().fg(source_color(info.id))
        };
        spans.push(Span::styled(format!(" {}", info.id), id_style));
        spans.push(Span::styled(format!(" {mark} "), style));
    }
    if let Some((info, Status::Failed(e))) = app
        .sources
        .iter()
        .find(|(_, s)| matches!(s, Status::Failed(_)))
    {
        spans.push(Span::styled(
            format!(" {}: {e}", info.id),
            Style::new().red(),
        ));
    } else {
        spans.push(Span::styled(
            "  n search  f filters  / text  ? help  q quit",
            Style::new().dark_gray(),
        ));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_help(f: &mut Frame) {
    const KEYS: &[(&str, &str)] = &[
        ("", "Search"),
        ("n", "new search: profession + keywords"),
        ("R  F5", "run the current search again"),
        ("", "Move & act"),
        ("j k ↓ ↑", "move   (PgDn PgUp, g G)"),
        ("J K", "scroll details"),
        ("o  Enter", "open in browser (marks as opened)"),
        ("space", "star / unstar"),
        ("", "Filter"),
        ("f", "filter panel: every filter on/off"),
        ("/", "quick text: words AND, -word excludes"),
        ("p", "only part-time / contract / freelance"),
        ("r", "only remote"),
        ("$", "only with salary"),
        ("a", "posted within: any → 24h → 3d → 7d …"),
        ("*", "only starred"),
        ("h", "hide already opened"),
        ("m", "hide military / defense"),
        ("s", "cycle source: all → one → … → all"),
        ("x", "reset all filters"),
        ("", "In the filter panel"),
        ("space", "toggle   (Enter edits text fields)"),
        ("o / a", "only this one / whole group on"),
        ("← →", "change 'posted within'"),
        ("", ""),
        ("q  Ctrl-C", "quit"),
    ];
    let lines: Vec<Line> = KEYS
        .iter()
        .map(|(k, v)| {
            if k.is_empty() {
                Line::from(Span::styled(format!(" {v}"), Style::new().cyan().bold()))
            } else {
                Line::from(vec![
                    Span::styled(format!("{k:>11}  "), Style::new().yellow()),
                    Span::raw(*v),
                ])
            }
        })
        .collect();
    let area = centered(f.area(), 58, lines.len() as u16 + 2);
    f.render_widget(Clear, area);
    f.render_widget(Paragraph::new(lines).block(panel(" Keys ", true)), area);
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let [v] = Layout::vertical([Constraint::Length(h.min(area.height))])
        .flex(Flex::Center)
        .areas(area);
    let [r] = Layout::horizontal([Constraint::Length(w.min(area.width))])
        .flex(Flex::Center)
        .areas(v);
    r
}
