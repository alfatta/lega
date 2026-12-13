# AGENTS.md

Guidance for AI coding agents working on Lega. Humans should read
[CONTRIBUTING.md](CONTRIBUTING.md); everything there applies to agents too.

## What this is

Lega is a desktop disk space visualizer written in Rust with
[GPUI](https://crates.io/crates/gpui). It scans a folder, shows it as a
treemap, and lets the user move files to the Trash. It is a single binary
crate; there is no workspace and no server.

## Commands

```sh
cargo build                   # debug build
cargo run --release -- <dir>  # run the app and scan <dir> right away
cargo test                    # unit tests (one Trash test is #[ignore]d on purpose)
cargo clippy --all-targets    # must be warning-free
cargo fmt                     # must be clean: cargo fmt --check
./scripts/bundle-macos.sh     # dist/Lega.app + dmg (macOS only)
.\scripts\bundle-windows.ps1  # dist\Lega.exe + zip (Windows only)
```

Run `cargo fmt`, `cargo clippy --all-targets` and `cargo test` before you
call a change done.

To check that Windows code still compiles from macOS or Linux:

```sh
rustup target add x86_64-pc-windows-msvc
cargo check --target x86_64-pc-windows-msvc --features blake3/pure
```

This needs an `llvm-rc` on `PATH` for `build.rs`; a stub script that exits 0
is enough for a check. It only type-checks; it does not prove the app runs on
Windows.

## Architecture

Layered, domain-driven. Dependencies point inward only:

```
ui  ->  application  ->  domain
 \-->  infrastructure  ->  domain
```

- `src/domain/`: pure model (file tree, categories, duplicates, review
  session, cleanup ledger, preferences). No I/O, no GPUI, no threads. Keep
  it that way: anything that touches the disk or the OS belongs in
  `infrastructure`.
- `src/application/`: state and coordination used by the UI
  (`Workspace`, background job progress and cancellation).
- `src/infrastructure/`: adapters to the OS and third-party crates
  (jwalk scanner, blake3 duplicate finder, trash, config file, system locale).
- `src/ui/`: GPUI views. `ui/app.rs` holds `LegaApp` and its phase state
  machine; `ui/app/*.rs` adds one feature screen each as `impl LegaApp` blocks.
- `src/i18n.rs`: shared by every layer that shows text; provides `t!`.
- `src/main.rs`: composition root only (window options, wiring).

## Rules that are easy to break

- **Never delete files permanently.** Every removal goes through
  `infrastructure::trash::move_to_trash`. Do not add `fs::remove_*` calls on
  user data.
- **All user-visible text goes through `t!`.** Add each new key to *both*
  `locales/en.toml` and `locales/id.toml` with the same placeholders. The test
  `i18n::tests::keys_used_in_code_exist` fails on missing keys, unused keys,
  or arguments that don't match the text's `{placeholders}`.
- **Don't write the `t!` macro call pattern in comments or strings outside
  `src/i18n.rs`.** That test scans source text, so a commented-out call counts
  as a real one. Describe keys in prose instead.
- **Counts need a singular form.** When text shows a number, add a `_one`
  variant for 1 (see `freed.items_one`) instead of producing "1 items".
- **Platform differences use `cfg!`/`#[cfg]`.** macOS uses `cmd-` key
  bindings, a transparent title bar and Finder; Windows/Linux use `ctrl-`
  and a native title bar. GPUI's `KeyBinding::new` does not understand the
  `secondary-` modifier; using it crashes the app on startup.
- **GPUI is pinned to `=0.3.0`.** Its API changes between versions; don't
  bump it as a drive-by change. Look up the 0.3.0 API instead of guessing.
- **Long work runs off the UI thread** and reports through
  `application::progress` (`ScanProgress`, `DuplicateProgress`), which also
  carries cancellation.

## Code style

- English for all code, comments and doc comments.
- Every public item gets a doc comment that says what it does and why, not
  how; module files start with a `//!` summary.
- Prefer small, named helpers over long `render` functions.
- Tests live next to the code in `#[cfg(test)] mod tests`. Domain types are
  tested without I/O; `domain::file_tree::fixtures::sample_tree()` gives a
  small tree to work with.

## Commits

[Conventional Commits](https://www.conventionalcommits.org/) in English:
`feat:`, `fix:`, `refactor:`, `docs:`, `build:`, `ci:`, `test:`, `chore:`,
with an optional scope (`docs(readme): ...`). Subject in the imperative mood,
lowercase, no trailing period. Use the body for the why and a bullet list of
notable changes. Only commit when asked.

## Docs images

`docs/*.png` (1080 px wide) and `docs/demo.gif` (720 px wide) are taken from
the app in English with the dark theme. If a UI change makes them outdated,
mention it rather than leaving stale screenshots. The website in `site/`
shows the same PNGs.

## Website (`site/`)

The landing page at https://lega.alfatta.dev is a static Astro project in
`site/`, deployed as a static-assets-only Cloudflare Worker (`lega-site`, see
`site/wrangler.jsonc`) by `.github/workflows/site.yml` on pushes to `main`.
The Rust rules above do not apply there.

```sh
cd site && npm install
npm run dev       # local dev server
npm run check     # astro check, must report 0 errors
npm run build     # must succeed before a change is done
```

- Site text goes in `site/src/i18n/en.ts` and `id.ts` (same keys; the `id`
  file is type-checked against `en`). Do not add site text to `locales/`:
  the app's i18n test rejects keys the app does not use.
- The version and repository URL come from `Cargo.toml` via
  `site/src/lib/project.ts`; do not hard-code them.
- Keep the site fully static. Adding on-demand rendering would need the
  `@astrojs/cloudflare` adapter and a different Worker setup.
