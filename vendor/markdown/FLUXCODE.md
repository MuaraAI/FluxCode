# markdown 1.0.0, as FluxCode builds it

A copy of [markdown-rs](https://github.com/wooorm/markdown-rs) 1.0.0 from crates.io
(MIT, see `license`) with one change in `src/tokenizer.rs`, taken from upstream PR
[wooorm/markdown-rs#285](https://github.com/wooorm/markdown-rs/pull/285).

`Tokenizer::move_one` never pushed a line start for the first line, so when the first
line had no skip, later line starts landed one index early in `column_start`. An
unclosed frontmatter fence (`---` or `+++`) left stale skips behind, so lines after
it skipped their container checks. A list at EOF without a trailing newline produced
an unbalanced event stream: debug builds panicked with a subtraction overflow in
`list_item::resolve`, and release builds panicked with an index out of bounds in
`skip_opt_impl`.

The change pads the missing first-line entry with a `while` loop, so every line start
sits at its own index. Upstream last released 1.0.0 in April 2025 and PR #285 is
still open, so FluxCode carries the fix here. The regression test is in
`src/agent/markdown.rs`.
