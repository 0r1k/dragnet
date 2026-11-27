# dragnet

**One terminal UI over many job boards.** Pick a profession (DevOps,
Python, QA, design and about forty more), and dragnet searches Djinni,
DOU, Himalayas, Remotive and Remote OK in parallel. It merges and
de-duplicates the results, and a panel of filters you switch on and off
narrows them down. Each board is a small Rust module, and
[adding your own takes one file and one pull request](CONTRIBUTING.md).

```
 dragnet  Go developer  12/59  part-time·contract  ≤7d  remote  no military
╭ Jobs ───────────────────────────────────────╮╭ Filters ─────────────────────────────╮
│▶   3d ▍Backend Engineer (Python / Go) · Req ││ Employment                           │
│    4d ▍Senior Golang Developer contract · G ││  [ ] full-time                  54   │
│    5d ▍Golang Engineer $ · Everwest         ││  [x] part-time                   1   │
│    7d ▍Software Engineer (Golang) · RiseGui ││  [x] contract                   10   │
│                                             ││ Posted                               │
│                                             ││  ‹ last 7 days ›                     │
│                                             ││ Only                                 │
│                                             ││  [x] remote                     89   │
╰─────────────────────────────────────────────╯╰─ space toggle · o only · a all ──────╯
 djinni 15 1s  dou 21 1s  himalayas 20 1s  remoteok 0 3s  remotive 3 1s   n search  f filters
```

## Install

Requires Rust 1.85+.

```sh
git clone <this repo> dragnet && cd dragnet
cargo install --path .
```

## Search

Run `dragnet` and press **`n`**. Type a few letters to narrow the
profession list ("pyt", "qa", "design"), pick one, and optionally add
keywords in the second field (`Tab`), comma-separated: `django, fastapi`.
`Enter` starts the search. dragnet remembers it and resumes it on the
next start.

How a profession is searched depends on the board:

- **boards with categories** (Djinni, DOU) use their own category, which
  is precise, and keywords refine inside it;
- **boards without** (Himalayas, Remote OK, Remotive) get text phrases,
  and the results are re-checked word by word so "Go" does not match
  "Google".

Anything that is not in the catalogue can be typed as plain text: `zig`,
`sap basis`, `webflow`.

From the command line:

```sh
dragnet -p python                          # profession (see --list-professions)
dragnet -p python -k django -k fastapi     # profession + keywords
dragnet -k "kotlin multiplatform"          # keywords only
dragnet -s djinni,dou -p qa-automation     # only some sources
dragnet --list-professions
dragnet --list-sources
```

## Filters

Press **`f`** to open the filter panel next to the list. Every filter is
an independent switch, the list updates as you toggle, and the numbers
show how many of the current results each option covers. Filters are
saved and still apply after a new search or a restart.

| Group | Options |
|---|---|
| Employment | full-time, part-time, contract, freelance, internship, not stated |
| Seniority | junior/intern, middle, senior, lead/principal, not stated (guessed from the title when the board does not say) |
| Posted | any time, 24 h, 3, 7, 14, 30 days |
| Only | remote, salary is shown, starred |
| Hide | military/defense (on by default, EN and UA wording), already opened |
| Text | location contains any of `europe, poland`; exclude any of `kubernetes, java` |
| Sources | each board on/off |

Hiding **full-time** does more than hide: dragnet searches again and asks
the boards for part-time and contract jobs directly (Djinni
`employment=parttime`, Himalayas per employment type, DOU by wording).
Otherwise such jobs rarely show up in the first pages. The header shows
`· part-time/contract` while that search is active.

In the panel: `space` toggles, `o` keeps **only** this option of its group,
`a` turns the whole group back on, `←` `→` change "posted", `Enter` edits
a text field, and `x` resets everything. The active filters are shown as
chips in the header.

Shortcuts work without opening the panel:

| Key | Toggle |
|---|---|
| `p` | only part-time / contract / freelance |
| `r` | only remote |
| `$` | only with salary |
| `a` | posted within: any → 24h → 3d → 7d → 14d → 30d |
| `*` | only starred |
| `h` | hide already opened |
| `m` | hide military / defense |
| `s` | sources: all → only one → the next → … → all |
| `x` | reset all filters |
| `/` | quick text filter: every word must match, `-word` excludes |

## Other keys

| Key | Action |
|---|---|
| `j` `k` `↓` `↑`, `PgDn` `PgUp`, `g` `G` | move |
| `J` `K` | scroll the details |
| `o` / `Enter` | open the posting in your browser (marks it opened, shown dimmed) |
| `space` | star or unstar |
| `n` | new search |
| `R` / `F5` | run the current search again |
| `?` | help |
| `q` | quit |

The status line shows each source: `…` while loading, the job count when
done, and `✗` with the error if it failed. A failing source never blocks
the others.

## Scripts and sharing

```sh
dragnet -p devops --dump md > jobs.md           # Markdown list of links
dragnet -p devops --dump json | jq '.[].url'    # full data
dragnet -p devops --dump md --flexible          # only part-time / contract / freelance
dragnet -p devops --dump md --saved-filters     # apply the filters saved in the TUI
```

Progress goes to stderr, results to stdout. `--dump` uses the default
filters (military/defense hidden) unless you pass `--saved-filters`.

## Sources

| id | Board | Method | Categories | Coverage |
|---|---|---|---|---|
| `djinni` | [Djinni](https://djinni.co) | JSON-LD in search pages | yes | Ukrainian IT market, many remote roles open to Europe |
| `dou` | [DOU](https://jobs.dou.ua) | RSS | yes | Ukrainian IT market, 25 newest per search |
| `himalayas` | [Himalayas](https://himalayas.app) | JSON API | no | remote worldwide, real part-time/contract field |
| `remoteok` | [Remote OK](https://remoteok.com) | JSON feed, filtered locally | no | remote worldwide, latest ~100 |
| `remotive` | [Remotive](https://remotive.com) | JSON feed, filtered locally | no | remote, mostly US/worldwide, latest ~20 |

dragnet only reads public pages and feeds. It never logs in, stores no
cookies, identifies itself with its own User-Agent, and pauses between
requests to the same board (`--delay-ms`, default 800).

**Missing a board or a profession?** [CONTRIBUTING.md](CONTRIBUTING.md)
walks through adding a source from an empty file to a merged PR, including
how to map professions to the board's categories.
[`docs/source-template.rs`](docs/source-template.rs) is a working
starting point.

## Your data

Everything stays in `~/.local/share/dragnet/` (`$XDG_DATA_HOME/dragnet`):
`starred.json`, `opened.json`, `filters.json`, `last_search.json`. Delete
the folder to start fresh.

## Project layout

```
src/
  main.rs          CLI, event loop, --dump
  model.rs         Job, Employment, Seniority, Query → Search   ← read to add a source
  source.rs        Source trait, Ctx (HTTP client)              ← and this
  professions.rs   profession catalogue + per-board categories
  sources/         one file per board + mod.rs registry
  fetch.rs         runs sources concurrently, cancels stale searches
  filters.rs       every filter and its matching logic
  app.rs           state and keys: list, filter panel, search dialog
  ui.rs            ratatui rendering
  store.rs         JSON files in the data dir
  util.rs          html_to_text, dates, salary, employment/seniority guessing, word matching
fixtures/          synthetic responses the tests parse (no network in tests)
docs/              source template (compiled and tested with the crate)
```

## License

MIT
