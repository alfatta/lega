# Lega

**See what fills your disk, then clean it up safely.**

Lega shows the contents of a folder as colored boxes: the bigger the box, the
bigger the file. Within seconds you can see which files take up the most space,
then move them to the Trash. Everything runs offline, with no account.

![Lega demo](docs/demo.gif)

## Features

- **Background scanning.** Progress is shown live, the scan can be cancelled at
  any time, and the app stays responsive.
- **Treemap.** Box size is proportional to file size. Click a folder to step
  into it, then use the breadcrumb or the "Up" button to go back.
- **Colors by file type.** Video, images, audio, documents, archives and code
  each have their own color, with a legend showing each type's share.
- **List.** A list view sorted from largest to smallest.
- **Move to Trash, with confirmation.** Nothing is ever deleted permanently.
  Trashed items can be restored from the Trash (on macOS "Put Back" works too).
  The total space freed is shown in the header.
- **Duplicates.** Lega finds files of 1 MB or more with identical content
  (using blake3) and shows how much space you could save.
- **Review mode.** Lega walks you through the largest files one at a time, and
  you just choose *Keep* or *Trash*. Shortcuts: `S`/`→`/Space to keep, `B`/`⌫` to trash.
- **Theme and language.** Light, dark or follow the system; English or
  Indonesian, or follow the system language. Open it with ⌘, (Ctrl+, on
  Windows/Linux) or the ⚙ button.

| Treemap | Confirmation |
| --- | --- |
| ![Treemap](docs/treemap.png) | ![Move to Trash confirmation](docs/confirm.png) |
| **Duplicates** | **Review** |
| ![Duplicates](docs/duplicates.png) | ![Review mode](docs/review.png) |

## Download and install

### macOS

1. Download `Lega-<version>-macos-arm64.dmg` from the **Releases** page.
2. Open the dmg and drag **Lega** into the **Applications** folder.
3. Lega is not notarized by Apple yet, so macOS refuses to open it the first
   time. To open it, do one of the following:
   - right-click **Lega** in Applications, choose **Open**, then **Open** again;
   - go to **System Settings → Privacy & Security** and click **Open Anyway**;
   - run this in Terminal: `xattr -dr com.apple.quarantine /Applications/Lega.app`
4. The first time you trash a file, macOS asks whether Lega may control
   Finder. Choose **OK**. This permission is what makes "Put Back" work in the
   Trash.

The macOS binary is currently built for Apple Silicon (arm64) only.

### Windows (experimental)

1. Download `Lega-<version>-windows-x86_64.zip` from the **Releases** page.
2. Extract it and run `Lega.exe`. No installer is needed.
3. The exe is not code-signed, so SmartScreen may warn you the first time.
   Click **More info → Run anyway**.

Trashed items go to the **Recycle Bin**.

## How to use

1. Click **Scan Home folder** (or **Choose another folder…**) and wait for the
   scan to finish.
2. Hover over a box to see its name and size. Click a folder to step into it.
3. Click a file (or right-click a folder) to select it, then choose
   **Move to Trash**.
4. **Empty the Trash** to actually get the space back. Lega itself never
   deletes anything permanently.

## Building from source

You need Rust (edition 2024, latest stable toolchain), plus the platform tools
below.

```sh
cargo run --release                  # open the app
cargo run --release -- ~/Downloads   # scan a specific folder right away
cargo test                           # unit tests
```

GPUI is pinned at version `0.3.0`.

### macOS

Requires Xcode or the Command Line Tools.

```sh
./scripts/bundle-macos.sh   # builds dist/Lega.app and dist/Lega-<version>-macos-<arch>.dmg
```

Metal shaders are compiled at runtime (the `runtime_shaders` feature), so the
build does not need the `metal` compiler from full Xcode.

### Windows

Requires:

- Rust with the MSVC toolchain (`x86_64-pc-windows-msvc`, the rustup default).
- Visual Studio Build Tools with the **Desktop development with C++** workload,
  including a **Windows 10/11 SDK**. The SDK provides `rc.exe`, which embeds
  the icon and version info, and `fxc.exe`, which GPUI uses to compile its
  DirectX shaders in release builds. If `fxc.exe` is not found
  automatically, point the `GPUI_FXC_PATH` environment variable at it.

```powershell
.\scripts\bundle-windows.ps1   # builds dist\Lega.exe and dist\Lega-<version>-windows-<arch>.zip
```

Release builds use the Windows GUI subsystem, so no console window appears.
Debug builds (`cargo run`) keep the console, which helps when reading logs.

### CI

`.github/workflows/build.yml` runs the tests and builds the macOS dmg and the
Windows zip. It runs when a `v*` tag is pushed, or when started manually, and
uploads both files as workflow artifacts. A tag run also creates a **draft**
GitHub Release named after the tag with both files attached: check it on the
Releases page, then publish it.

## How it works

- **Scanning** uses [jwalk](https://crates.io/crates/jwalk) in parallel.
  - Sizes come from the blocks actually allocated on disk, not the logical
    size, so totals come close to `du`.
  - Hard links and repeated folders are counted only once (checked by
    device + inode on Unix).
  - Symlinks are not followed.
  - Folders that can't be read are skipped and listed in the "skipped" panel.
- **The treemap** uses the *squarified* algorithm so boxes stay close to square
  and easy to read.
- **Move to Trash** uses [trash](https://crates.io/crates/trash). On macOS it
  goes through Finder so "Put Back" keeps working, and falls back to
  NSFileManager if Finder fails. On Windows it uses the Recycle Bin.
- **Duplicates** are found in stages: files are first grouped by size, then by
  a hash of their first 64 KB, and finally by a full-content
  [blake3](https://crates.io/crates/blake3) hash.

## Settings

Settings are stored in `config.toml` inside the system config folder:

- macOS: `~/Library/Application Support/lega/config.toml`
- Windows: `%APPDATA%\lega\config.toml`
- Linux: `~/.config/lega/config.toml`

```toml
theme = "system"     # system | light | dark
language = "system"  # system | id | en
```

All app text lives in `locales/en.toml` and `locales/id.toml`. To add or
change text, edit both files. `cargo test` checks that both have the same keys,
and that every key used in the code exists.

## Known limitations

- The Windows build is experimental: the code type-checks for Windows and CI
  builds it, but it has not been tested much on real machines. On Windows,
  sizes are logical file sizes, and hard links may be counted more than once.
- There is no Linux binary yet. The code is cross-platform but untested there.
- The macOS app is only ad-hoc signed and not notarized (see the install steps
  above). The Windows exe is not signed.
- APFS clones and snapshots are not detected, so cloned files count in full
  even though they share blocks.
- jwalk is no longer actively developed. If it causes problems later,
  `dua-core` is a candidate replacement.

## Project structure

The code is organized in layers (domain-driven). Inner layers know nothing
about outer layers.

```
src/
  main.rs                   composition root: window setup and wiring between layers
  i18n.rs                   per-language text and the t!() macro
  domain/                   core model, with no I/O and no UI
    file_tree.rs            file/folder tree (FileTree) and its builder
    category.rs             file types by extension
    scan_report.rs          scan result, skipped locations, errors
    duplicates.rs           duplicate groups and their candidates
    review.rs               Review mode session (keep/trash)
    cleanup.rs              Trash errors and total space freed
    preferences.rs          theme and language settings
  application/              state and coordination for the UI
    workspace.rs            the scan being explored (current folder, selection)
    progress.rs             progress and cancellation for background jobs
  infrastructure/           adapters to the OS and third-party crates
    filesystem_scanner.rs   parallel scanning (jwalk)
    duplicate_finder.rs     blake3 hashing
    trash.rs                move to Trash
    preferences_store.rs    config.toml
    system_locale.rs        system language
  ui/                       GPUI views
    app.rs                  main view and its state machine
    app/                    one screen per feature: treemap, list, duplicates,
                            review, confirmation & Trash, settings
    treemap/                squarified algorithm and box layout
    theme.rs, format.rs, labels.rs, components.rs, menu.rs, preferences.rs
build.rs                    Windows only: embeds the icon and version info in the exe
locales/                    per-language text (en.toml, id.toml)
packaging/macos/            Info.plist
packaging/windows/          lega.ico
scripts/                    bundle-macos.sh, bundle-windows.ps1
.github/workflows/          CI build for macOS and Windows
assets/                     icons
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for setup, guidelines and the commit
message format. AI coding agents should also read [AGENTS.md](AGENTS.md).

## License

Lega is licensed under the [Apache License, Version 2.0](LICENSE).
Copyright 2026 Alfatta Rezqa Winnersyah; see [NOTICE](NOTICE).
