<!-- Adding a source? Fill in everything below. Other PRs: describe the change and delete the source sections. -->

## What

New source: `<id>` → <board URL>

## Endpoint

<!-- Which URL, and why this method: JSON API / RSS / JSON-LD / HTML. Paste the module doc comment if it explains it. -->

## Coverage

<!-- Regions, languages, kind of jobs. Same text as SourceInfo::coverage. -->

## Sample output

```
$ cargo run -- -s <id> -p python --dump md | head
```

## Checklist

- [ ] Public data only: no login, cookies, API keys or CAPTCHA
- [ ] All HTTP goes through `Ctx` (`get_text` / `get_json`, or `client()` + `pause()`)
- [ ] Respects `query.pages` and stops on an empty page
- [ ] Board terms / robots.txt allow it; any attribution rule is followed
- [ ] `parse()` is pure and has a test against `fixtures/<id>.*`
- [ ] Fixture is small and synthetic (no real companies, people or job texts)
- [ ] URLs are absolute and stripped of tracking parameters
- [ ] Registered in `src/sources/mod.rs`, alphabetical
- [ ] Uses `query.searches(ID)` instead of reading `query.keywords` directly
- [ ] Honours `query.flexible` if the board can filter part-time/contract server-side
- [ ] Checked that filter parameters really filter (e.g. category past the last page)
- [ ] If the board has categories: values added to `src/professions.rs` and each checked in a browser
- [ ] `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` pass
