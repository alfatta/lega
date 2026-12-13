# Contributing to Lega

Thanks for helping out. This guide covers how to set up, what a good change
looks like, and how to send it.

## Setup

1. Install Rust (stable, edition 2024) with [rustup](https://rustup.rs).
2. Install the platform tools:
   - **macOS:** Xcode or the Command Line Tools (`xcode-select --install`).
   - **Windows:** Visual Studio Build Tools with the *Desktop development
     with C++* workload and a Windows 10/11 SDK. Use the MSVC toolchain.
   - **Linux:** untested so far; you will need the usual GPUI dependencies
     (X11/Wayland and Vulkan development packages).
3. Clone and run:

   ```sh
   git clone https://github.com/alfatta/lega.git
   cd lega
   cargo run -- ~/Downloads
   ```

## Before you open a pull request

All of these must pass; CI runs the tests on every tag build.

```sh
cargo fmt --check
cargo clippy --all-targets   # no warnings
cargo test
```

One test, `real_trash_moves_file_out_and_into_trash`, is ignored by default
because it moves a real file into your Trash. Run it on purpose with
`cargo test -- --ignored` when you change `src/infrastructure/trash.rs`.

If your change affects the UI, run the app and try it by hand. Say in the pull
request what you tried and on which OS.

## Project layout

The code is split into layers, and each layer may only depend on the ones
inside it:

| Layer | Folder | Holds |
| --- | --- | --- |
| Domain | `src/domain/` | The core model. No I/O, no UI. |
| Application | `src/application/` | UI state and background job coordination. |
| Infrastructure | `src/infrastructure/` | File system, Trash, config file, OS locale. |
| UI | `src/ui/` | GPUI views, theme, menus. |

`src/main.rs` wires them together, and `src/i18n.rs` provides translated text
to every layer. The [README](README.md#project-structure) lists every file.

When adding a feature, put the rules in `domain`, the OS access in
`infrastructure`, and keep `ui` focused on drawing and handling input.

### Website

`site/` is the landing page at <https://lega.alfatta.dev>, an
[Astro](https://astro.build) project that is separate from the Rust crate. It
needs Node.js 22.23.4 or later:

```sh
cd site
npm install
npm run dev       # http://localhost:4321
npm run check     # type-check
npm run preview   # build, then serve it with the Cloudflare runtime
```

The page reads the version and repository URL from `Cargo.toml` and the
screenshots from `docs/`, so those stay the single source. Its text lives in
`site/src/i18n/en.ts` and `id.ts`, not in `locales/`. A push to `main` that
touches `site/`, `docs/*.png` or `Cargo.toml` deploys it through
`.github/workflows/site.yml`.

## Guidelines

### Safety first

Lega must never delete anything permanently. Removals always go to the Trash
(Recycle Bin on Windows) through `infrastructure::trash`, after the user
confirms. Pull requests that delete user files directly will not be merged.

### Text and translations

All text the user sees lives in `locales/en.toml` and `locales/id.toml`.

- Add every new key to **both** files, with the same `{placeholders}`. If you
  don't speak Indonesian, add your best attempt and say so in the pull
  request; a maintainer will fix it.
- Look the text up in code with the `t!` macro, passing every placeholder as
  an argument.
- Add a `_one` variant when the text contains a count, so "1 item" doesn't
  become "1 items".
- `cargo test` fails if a key is missing, unused, or called with the wrong
  arguments.

To add a whole new language, add a variant to `domain::preferences::Language`,
a matching locale file in `src/i18n.rs`, and an option in the settings panel.

### Code style

- Write code, comments and doc comments in English.
- Give public functions and types a doc comment that explains what they do
  and why.
- Keep platform-specific code behind `cfg!(target_os = "...")` or `#[cfg]`,
  and keep the macOS and Windows behavior in mind when you touch menus,
  shortcuts, the title bar or the Trash.
- Add tests for domain and infrastructure logic. UI code is checked by hand.
- Don't upgrade GPUI in an unrelated pull request: it is pinned to `=0.3.0`
  on purpose.

### Screenshots

If your change visibly alters the UI, update the matching image in `docs/`
(English UI, dark theme; PNGs 1080 px wide, the GIF 720 px wide), or mention
in the pull request that they need updating. The website uses the same
images, so it picks up the new ones on its next deploy.

## Commit messages

Use [Conventional Commits](https://www.conventionalcommits.org/), in English:

```
<type>(<optional scope>): <short summary in the imperative mood>

<optional body: why the change was made, and notable details>
```

Common types: `feat`, `fix`, `refactor`, `docs`, `test`, `build`, `ci`,
`chore`, `perf`. Examples:

```
feat(review): add undo for the last trashed file
fix: count hard links once on Windows
docs(readme): explain the Windows SmartScreen warning
```

Keep each commit focused on one change, and keep the summary under about 72
characters.

## Pull requests

1. Branch off `main` (`feat/review-undo`, `fix/windows-hardlinks`, ...).
2. Keep the pull request small and about one thing.
3. Describe what changed, why, and how you tested it (OS included).
4. Make sure the checks above pass.

## Releases

Maintainers release by pushing a version tag:

```sh
git tag v0.2.0
git push origin v0.2.0
```

The `Build` workflow then tests the code, builds the macOS dmg and the Windows
zip, and opens a **draft** GitHub Release with both attached. Check the draft,
write the release notes, and publish it. Bump `version` in `Cargo.toml` before
tagging so the file names match.

## License

Lega is licensed under the [Apache License, Version 2.0](LICENSE). By
submitting a contribution, you agree that it is licensed under the same terms,
as described in section 5 of the license. Keep the [NOTICE](NOTICE) file intact
when you redistribute Lega.

## Reporting bugs

Open an issue with your OS and version, what you did, what you expected, and
what happened. A screenshot helps for anything visual. For a folder that scans
wrongly, the size Lega shows next to the output of `du -sh <folder>` (macOS
and Linux) is very useful.
