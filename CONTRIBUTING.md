# Contributing to dragnet

The most useful contribution is **a new source**: a job board dragnet can
read. A source is one Rust file with one function to write. You do not
have to touch the UI, the filters or the export. This guide walks you from
an empty file to a merged pull request.

- [How a source fits in](#how-a-source-fits-in)
- [Before you write code: pick an endpoint](#before-you-write-code-pick-an-endpoint)
- [Step by step](#step-by-step)
- [Professions and categories](#professions-and-categories)
- [Filling in a `Job`](#filling-in-a-job)
- [Helpers you get for free](#helpers-you-get-for-free)
- [Tests and fixtures](#tests-and-fixtures)
- [Rules every source must follow](#rules-every-source-must-follow)
- [Opening the pull request](#opening-the-pull-request)
- [Other contributions](#other-contributions)

## How a source fits in

```
 main.rs ──► fetch.rs ── one task per source ──► your Source::fetch(ctx, query)
                                                      │ ctx.get_text / get_json
                                                      ▼
                                                  job board
                                                      │ body
                                                      ▼
 app.rs  ◄── Vec<Job> ─────────────────────────── your parse(body)
   │  de-duplicate by URL, filter, sort, star
   ▼
 ui.rs   render   (or --dump json|md)
```

Everything a source needs to know is in two small files:

| File | What it holds |
|---|---|
| [`src/source.rs`](src/source.rs) | the `Source` trait, `SourceInfo`, and `Ctx` (the shared HTTP client) |
| [`src/model.rs`](src/model.rs) | `Job`, `Employment`, `Seniority`, `Query`, `Search` |
| [`src/professions.rs`](src/professions.rs) | the profession catalogue and each board's category value for it |

The trait is short:

```rust
#[async_trait]
pub trait Source: Send + Sync {
    fn info(&self) -> SourceInfo;
    async fn fetch(&self, ctx: &Ctx, query: &Query) -> anyhow::Result<Vec<Job>>;
}
```

Sources run at the same time, each in its own task. Requests inside one
source run one after another, with a pause in between. You write
straightforward sequential code and the boards are not hammered.

## Before you write code: pick an endpoint

Open the board in a browser, open DevTools → Network, run a search, and
look for the cheapest stable way to get the results. In order of
preference:

1. **A public JSON API or a JSON request the page makes itself.** This is
   the most stable option. Example: [`himalayas.rs`](src/sources/himalayas.rs).
2. **An RSS/Atom feed.** Example: [`dou.rs`](src/sources/dou.rs).
3. **schema.org `JobPosting` JSON-LD embedded in the HTML.** Search the
   page source for `application/ld+json`. Many boards ship it for Google
   Jobs. Example: [`djinni.rs`](src/sources/djinni.rs).
4. **Plain HTML parsed with CSS selectors.** This is the most fragile, so
   use it as a last resort. Example: [`docs/source-template.rs`](docs/source-template.rs).

If the board has no search and only a "latest jobs" feed, fetch it once
and filter locally with `util::matches_words`. Example:
[`remoteok.rs`](src/sources/remoteok.rs).

Also note whether the board has **categories** (a "Python", "QA" or
"DevOps" dropdown that changes a URL parameter). Searching by category is
much more precise than free text; see
[Professions and categories](#professions-and-categories).

Check these before you start:

- `curl -A 'Mozilla/5.0' '<url>'` returns the data without cookies. If it
  needs a login, a session cookie, a CAPTCHA or JavaScript rendering,
  **stop**: such sources are not accepted (see the [rules](#rules-every-source-must-follow)).
- The board's terms or `robots.txt` do not forbid automated access to
  that path. If the board publishes an API policy, follow it and quote it
  in the module doc comment (see `remotive.rs` and `remoteok.rs`).

## Step by step

We will add an imaginary board, **Example Jobs**, with id `example`.

### 1. Copy the template

```sh
cp docs/source-template.rs src/sources/example.rs
```

The template is a complete, compiling, tested HTML source. Every place you
need to change is marked `TODO`.

### 2. Fill in `info()`

```rust
SourceInfo {
    id: "example",                  // lowercase, unique, never renamed later
    name: "Example Jobs",
    homepage: "https://jobs.example.com",
    coverage: "Remote jobs in the EU, English only",
}
```

`id` ends up in `--source example`, in every `Job::source`, and in users'
starred lists, so choose it once. `coverage` is shown by
`dragnet --list-sources`. Write who the board is for so users can decide
whether to enable it.

### 3. Write `parse()` and `fetch()`

Split the work in two:

- `parse(body) -> Vec<Job>`: a **pure function**. It takes a string or a
  `serde_json::Value` and returns jobs, with no network access. This is
  where your effort goes, and it is what the tests cover.
- `fetch(ctx, query)`: asks the query what to search for, builds URLs,
  calls `ctx.get_text()` or `ctx.get_json()`, and hands the body to
  `parse()`.

Do not read `query.profession` or `query.keywords` yourself. Call
`query.searches(ID)`: it already resolved the user's profession and
keywords into a list of `Search { category, text }` for **your** board:

| User asked for | Your board has a category for it | You get |
|---|---|---|
| profession only | yes | one `Search { category: Some("Python"), text: None }` |
| profession only | no | one `Search { category: None, text: Some(phrase) }` per `Profession::search` phrase |
| profession + keywords | yes | one per keyword: `Search { category: Some(..), text: Some(kw) }` |
| keywords only | – | one per keyword: `Search { category: None, text: Some(kw) }` |
| nothing | – | one `Search { category: None, text: None }`: the latest jobs |

Map `category` and `text` onto your board's URL parameters, leaving out
whichever is `None`. The pagination loop every built-in source uses:

```rust
for search in query.searches(ID) {
    for page in 1..=query.pages {
        let mut params = vec![("page", page.to_string())];
        if let Some(c) = search.category { params.push(("category", c.to_string())); }
        if let Some(t) = &search.text   { params.push(("q", t.clone())); }
        let url = Url::parse_with_params(SEARCH, &params)?;
        let found = parse(&ctx.get_text(url.as_str()).await?);
        let last_page = found.is_empty();
        jobs.extend(found);
        if last_page { break; }
    }
}
```

**`query.flexible`**: the user hides full-time jobs and wants part-time,
contract or freelance. If your board can filter by employment type
server-side, add that parameter when it is set (`djinni.rs` adds
`employment=parttime`, `himalayas.rs` runs once per `employment_type`).
Otherwise part-time jobs rarely reach the first pages. Ignoring it is
never wrong, only less complete, because the app filters locally anyway.

**Never trust a filter parameter blindly.** Some boards silently ignore an
unknown or exhausted filter and return everything: Djinni past the last
page of a category, Remotive for any `category` or `search`. If the
response tells you what each job is (a category field, an employment
type), re-check it in `fetch` as `djinni.rs` does with `in_category`.

If the board's own text search is fuzzy (it returns sales jobs for
"devops"), keep only real matches with
`.filter(|j| util::matches_words(j, text))`, as `himalayas.rs` does.

Always build query strings with `Url::parse_with_params`, never with
`format!`, because keywords contain spaces and non-ASCII text
("системний адміністратор").

Return `Err` only when the whole source failed: network down, HTTP 4xx,
or a response that is not the expected format. Skip a single malformed
posting (`filter_map` + `?`) instead of failing the batch. The UI shows
the error next to the source name and keeps the other sources' results.

### 4. Register it

In [`src/sources/mod.rs`](src/sources/mod.rs) add the module and one line
in `all()`, both **in alphabetical order by id**. A test enforces the
order so parallel PRs do not conflict:

```rust
mod djinni;
mod dou;
mod example;      // ← new
mod himalayas;
...
pub fn all() -> Vec<Arc<dyn Source>> {
    vec![
        Arc::new(djinni::Djinni),
        Arc::new(dou::Dou),
        Arc::new(example::Example),   // ← new
        Arc::new(himalayas::Himalayas),
        ...
```

### 5. Map professions to the board's categories (if it has any)

Skip this step if the board has no categories: professions then reach you
as text automatically.

Otherwise open [`src/professions.rs`](src/professions.rs) and add
`("example", "<value>")` to the `categories` of every profession the
board supports, using the **exact** value the board puts in its URL:

```rust
p!("python", "Python developer", DEV, ["python developer"],
   [("djinni", "Python"), ("dou", "Python"), ("example", "python")]),
//                                           ^^^^^^^^^^^^^^^^^^^^^ new
```

Check every value in a browser first. Some boards silently ignore an
unknown category and return everything (Djinni does), which looks like it
works and is wrong. A test fails if a pair names a source id that is not
registered.

### 6. Add a fixture and a test

Create `fixtures/example.html` (or `.json` / `.xml`) and point the test at
it:

```rust
let jobs = parse(include_str!("../../fixtures/example.html"));
```

See [Tests and fixtures](#tests-and-fixtures) for what to put in it.

### 7. Try it against the real board

```sh
cargo run -- --list-sources                              # your source is listed
cargo run -- -s example -p python --dump md              # by profession (category or text)
cargo run -- -s example -p python -k django --dump md    # profession + keyword
cargo run -- -s example -k "rust embedded" --dump md     # keyword only
cargo run -- -s example -p python --dump json | jq '.[0]'  # check every field
cargo run -- -s example -p python                        # look at it in the TUI
```

Try a profession your board has a category for and one it does not.

Check that links open the right posting (`o` in the TUI), that dates are
not all "today", that the company is not glued into the title, and that
the descriptions read like text, not HTML.

### 8. Run the same checks as CI

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Tests never touch the network, so they pass offline and in CI.

## Professions and categories

[`src/professions.rs`](src/professions.rs) holds the catalogue shown in
the search dialog (`n`) and by `--list-professions`. Each entry is one
line:

```rust
p!("qa-automation", "QA automation", QA, ["qa automation", "sdet"],
   [("djinni", "QA Automation"), ("dou", "QA"), ("remotive", "qa")]),
//  id (CLI, never rename)  name  group  text phrases  per-board categories
```

- **Text phrases** are used on boards with no category for it. Keep them
  short and specific. Generic words ("developer", "engineer", "senior")
  are ignored by `util::matches_words`, so `"golang"` works better than
  `"go developer"`.
- **Categories** are optional per board, so a profession only some boards
  categorise is fine.

**Adding a profession** is a PR of its own: one line in its group (groups
must stay contiguous, and a test checks it), plus the category values you
verified for each board.

## Filling in a `Job`

Start from `Job::new(ID, id, title, url)`, which sets the four required
fields and defaults the rest, then set what the board gives you:

| Field | Required | Notes |
|---|---|---|
| `source` | yes | set by `Job::new`; your `SourceInfo::id` |
| `id` | yes | the board's own id if it has one, otherwise the URL |
| `title` | yes | title only. Split "Title at Company" apart if the board glues them |
| `url` | yes | **absolute**, opens the posting in a browser. Also the de-duplication key, so strip tracking parameters (`?utm_source=…`) |
| `company` | no | |
| `location` | no | as the board writes it. Do not translate or normalise it |
| `remote` | no | `true` only when the board says so |
| `employment` | no | `Employment::parse_loose(field)` if the board has a field; otherwise `util::sniff_employment(&text)`. Drives the employment filters |
| `seniority` | no | set it only if the board has a level field. Otherwise leave `Unknown`, and the app guesses from the title |
| `salary` | no | human-readable; `util::salary_range` formats min/max/currency/period |
| `posted` | no | `util::parse_date` handles RFC 3339, RFC 2822, naive ISO and Unix time |
| `tags` | no | the board's categories or skills, if any |
| `description` | no | plain text: always run HTML through `util::html_to_text` |

If the board does not provide a field, leave it empty. Do not fill it with
a guess. The UI hides empty fields.

## Helpers you get for free

From [`src/source.rs`](src/source.rs):

- `ctx.get_text(url)` / `ctx.get_json::<T>(url)`: GET with the project
  User-Agent, timeouts, up to 3 retries with back-off on 429 and 5xx
  (honouring `Retry-After`), and the politeness pause afterwards.
- `ctx.client()` + `ctx.pause()`: for a POST or custom headers. Call
  `pause()` yourself after the request.

From [`src/util.rs`](src/util.rs):

- `html_to_text`: HTML, double-escaped HTML or plain text in, tidy plain
  text out (keeps paragraphs and `•` list items).
- `parse_date`, `from_unix`
- `sniff_employment`: part-time, freelance, contract or full-time, guessed
  from the text (EN/UA/DE wording, "20 hours per week" counts as part-time).
- `salary_range(min, max, currency, period)`
- `matches_words(job, text)`: whole-word match that ignores generic words.
  Use it for local filtering of feeds without search, and to tighten a
  board whose search is fuzzy.
- `contains_word(hay, word)`: the whole-word check on its own.

If you need something more than once, add it to `util.rs` with a test,
not inside your source.

## Tests and fixtures

Every source has at least one test that parses a fixture in `fixtures/`
and asserts on concrete values: ids, title, company, URL, employment,
location, and salary if present. The aim is that someone who breaks your
parser gets a red test that shows what changed.

How to make a fixture:

1. Save one real response: `curl -A 'Mozilla/5.0' '<url>' > /tmp/raw`.
2. Cut it down to **2–3 postings** and only the markup your parser reads.
   Fixtures should be a few KB, not a 300 KB page.
3. **Replace real content.** Use made-up companies ("Example Hosting"),
   short invented descriptions, and no real names, emails or phone
   numbers. Fixtures are committed to a public repo, and job texts belong
   to the people who wrote them.
4. Keep the edge cases your parser handles: a posting without salary,
   relative links, a list-valued field, the notice entry some APIs put
   first, and so on. Each one deserves an assertion.

When a board changes its markup and the source breaks, the fix PR should
update the fixture to the new shape **and** keep the test.

## Rules every source must follow

A PR that breaks any of these will not be merged:

1. **Public data only.** No logins, cookies, API keys, session tokens or
   CAPTCHA bypassing. If it needs credentials, it is not a dragnet source.
2. **Go through `Ctx`.** Do not create a separate `reqwest::Client`, do
   not spoof another User-Agent, and do not lower the delay.
3. **Be cheap.** Respect `query.pages`, stop paginating when a page comes
   back empty, and prefer one big request over many small ones. If the
   board has published limits, stay under them and say so in the module
   doc comment.
4. **Respect the board's terms.** If a board asks for attribution or a
   link back, the stored `url` must point to the board's own page.
5. **No panics on bad input.** Use `filter_map`, `?` and
   `unwrap_or_default`. `unwrap()` is fine only on constant selectors and
   regexes.
6. **Stay pure where it counts.** `parse()` takes no `Ctx` and does no I/O.
7. **Synthetic fixtures** (see above).
8. **One source per PR**, so it can be reviewed and reverted on its own.

## Opening the pull request

1. Fork, then create a branch named `source/<id>` (for example `source/example`).
2. Commit the source, its fixture, and the one-line registry change.
3. Open the PR. The template asks for:
   - the endpoint you used and why (API, RSS, JSON-LD or HTML)
   - who the board covers (regions, languages)
   - the output of `cargo run -- -s <id> -k devops --dump md | head`
   - confirmation of the checklist above

CI runs `fmt`, `clippy -D warnings` and the tests. A maintainer runs your
source once against the live board before merging.

**When a source breaks later.** Boards change their markup. If you see a
`✗` next to a source in the status line, open an issue with the error text,
or better, a PR titled `fix(<id>): …` with an updated fixture.

## Other contributions

Bug fixes, UI ideas and better heuristics in `util.rs` (for example
`sniff_employment` in more languages) are welcome too. For anything larger
than a source, such as new keybindings, config files or new export
formats, please open an issue first so we can agree on the shape.
