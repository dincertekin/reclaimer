# Developing Reclaimer

Reclaimer is a native desktop app written in Rust with
[egui](https://github.com/emilk/egui). Code follows the
[Rust Style Guide](https://doc.rust-lang.org/style-guide/) through `cargo fmt`,
is kept in small focused modules, avoids premature abstraction, and comments
explain *why* rather than *what*.

## Run it

You need [Rust](https://rustup.rs).

```bash
git clone https://github.com/dincertekin/reclaimer
cd reclaimer
cargo run                          # the app
cargo run -- path/to/disk.img      # open a disk image straight away
cargo run -- --diagnose            # print what Reclaimer can see (phones, drives)
cargo test                         # the test suite
```

## Project structure

```
src/
├── main.rs              # entry point, window, --diagnose
├── recovery/            # a whole scan, from a source to saved files; no UI code
│   ├── mod.rs           # run(), Source, FoundFile, ScanUpdate
│   ├── drive.rs         # drives and disk images: by name, then by content
│   ├── backup.rs        # iPhone backups
│   ├── phone.rs         # phones on a cable
│   └── output.rs        # safe, unique names for saved files
├── source/
│   ├── mod.rs           # BlockSource trait, FileSource, Piece + save()
│   ├── window.rs        # read-ahead buffer: few large aligned reads
│   └── drives/          # list and open physical drives, with the system's permission
├── fs/                  # deleted files by name: partitions, fat, exfat, ntfs;
│                        # unsupported.rs names the file systems we can't read
├── scanner/
│   ├── mod.rs           # carving: scan() finds files by content
│   └── formats/         # one carver per format; FORMATS table in mod.rs
├── phone/               # iphone_usb.rs, android.rs (cable), iphone.rs (backups),
│                        # messages.rs, whatsapp.rs (deleted messages in a backup),
│                        # keybag.rs (encrypted backups)
├── sqlite/
│   ├── mod.rs           # small read-only SQLite reader, with write-ahead logs
│   ├── record.rs        # decoding a row's bytes
│   ├── schema.rs        # column names from CREATE TABLE
│   └── deleted.rs       # deleted rows, from free space and old page copies
├── media.rs             # file categories and kinds, by extension
├── fuzz.rs              # tests only: damages files at random
└── ui/
    ├── mod.rs           # app state, frame loop, results from background threads
    ├── scan.rs          # starts and stops the scan thread
    ├── choose.rs        # screen 1: pick a drive, phone, backup or disk image
    ├── results/         # screen 2: overview with the map, toolbar, list, grid, inspector
    ├── theme/           # the design system: colours, font and text sizes, controls
    ├── drive_map.rs     # the drive as squares, coloured where files were found
    ├── menu.rs          # macOS: the menu bar and the About window
    ├── icons.rs         # Phosphor icons and the Reclaimer mark
    ├── thumbnails.rs    # background thumbnails with a capped cache
    ├── view.rs          # filters, sorting, list or grid
    ├── format.rs        # sizes, counts, dates and paths as text
    ├── desktop.rs       # Finder, Explorer or Files; the default folder
    └── tests.rs         # drives the real UI headlessly (egui_kittest)
```

## Libraries

| Crate | Purpose |
|-------|---------|
| `eframe` + `egui` | GUI: immediate-mode, pure Rust, no web technology |
| `egui-phosphor` | [Phosphor](https://phosphoricons.com) icons, as a font |
| `rfd` | Native file and folder pickers |
| `objc2`, `objc2-app-kit`, `objc2-foundation` | The macOS menu bar |
| `open` | Opens recovered files with the default app |
| `image` | App icon and thumbnails (PNG, JPEG, GIF); HEIC, AVIF and RAW thumbnails come from the system (`sips` on macOS, WIC on Windows, `heif-convert` on Linux), and so do video thumbnails (Quick Look, Explorer, `ffmpegthumbnailer`) |
| `plist`, `libc` | iPhone backups, `diskutil` output; disk ioctls, `authopen`, local time |
| `aes`, `aes-kw`, `cbc`, `pbkdf2`, `sha1`, `sha2` | Encrypted iPhone backups ([RustCrypto](https://github.com/RustCrypto)) |
| `idevice` | iPhone over USB: usbmuxd, pairing, AFC (TLS via `ring`) |
| `mtp-rs` | Android over USB (MTP; Windows' own MTP stack on Windows) |
| `tokio` | A small runtime for the two async phone libraries |
| `windows`, `windows-sys` | Drive geometry and model, HEIC (WIC) and video thumbnails on Windows |

## Disk space

Build output goes to `target/`, which Cargo never empties by itself.
`Cargo.toml` leaves debug info out of the dependencies to keep it small. Run
`cargo clean` to delete it all; the next build starts from scratch.

## Tests and fixtures

`cargo test` runs everything. Formats are tested against files made by
independent tools, so a test can't pass just because the code agrees with
itself:

| Fixture | Made by | Rebuild with |
|---------|---------|--------------|
| `testdata/photos.img`: two photos at known offsets | — | — |
| `testdata/fat12.img`, `fat16.img`, `exfat.img`: deleted files in folders | macOS | `testdata/make-fixtures.sh` |
| FAT32 volume | the `fatfs` crate, at test time | — |
| NTFS volume | built by hand in the tests (nothing here can format NTFS) | — |
| `testdata/sqlite-*.db`: a table tree, a write-ahead log, deleted rows | SQLite | `testdata/make-sqlite.py` |
| `photo.heic`, `photo.tif` | `sips` | — |
| `testdata/video.mov`: a video recorded sideways | macOS's own encoder | `testdata/make-video.swift` |
| `testdata/iphone-backups/` | Python and `openssl`, in Finder's backup layout | `testdata/make-iphone-backup.py` |

Parsers must never crash on damaged data. The `never_panic` tests damage
the fixtures at random (with a fixed seed, so failures reproduce) and feed
them to the file system readers, the carvers and the SQLite reader. For a
longer search, run them in debug mode, which also catches integer overflow:

```bash
FUZZ_N=5000 cargo test never_panic
```

The UI tests run the real app headlessly. Two extras:

```bash
RECLAIMER_SHOTS=/some/dir cargo test scan_an_image                        # a PNG per step
RECLAIMER_README_SHOTS=.github/assets cargo test readme_screenshots -- --ignored   # README screenshots
```

Each README screenshot is saved in light and dark. To see the interface on
Windows and Linux, with their own fonts, run the **Screenshots** workflow
from the Actions tab; the pictures are attached to the run.

## Icon and banner

The icon and banner are drawn in code. On macOS, `swift icons/make-icon.swift icons`
regenerates `icon.png`, `icon.icns`, `icon.ico` and
`.github/assets/banner.png` (the social preview for GitHub and
LinkedIn, with the text inside the central square so crops don't cut it). The README's logo is the same
mark as `logo.svg` and `logo-dark.svg` in `.github/assets/`, edited by hand.

## Building the app

| Platform | Command | Result |
|----------|---------|--------|
| macOS | `./packaging/macos/build-app.sh` | `target/release/Reclaimer.app`: drag it to Applications |
| Windows | `cargo build --release` | `target\release\Reclaimer.exe`, icon embedded, no console window |
| Linux | `./packaging/linux/install.sh` | installs to `~/.local` with a menu entry and icon |

`./packaging/macos/build-app.sh --universal` makes one app for both Apple
silicon and Intel Macs. The macOS app is signed ad hoc, not notarized: on
another Mac, open it once, then allow it in System Settings → Privacy &
Security → Open Anyway.

## Releasing

Raise `version` in `Cargo.toml`, commit, then tag that version:

```bash
git tag v0.1.0 && git push --tags
```

The [Release workflow](../.github/workflows/release.yml) builds the Mac,
Windows and Linux apps, attaches them to a new GitHub release with the list
of changes, and publishes it once all three are there. The README's download
links always point to the latest release.

To check Windows or Linux builds from a Mac without a C cross-compiler:

```bash
cargo clippy --target x86_64-pc-windows-msvc --no-default-features --features tls-rustcrypto
```

## Adding a file format

Create `src/scanner/formats/<name>.rs` with two functions:

```rust
pub fn matches(header: &[u8]) -> bool                 // does a file start here?
pub fn carve(w: &mut Window, start: u64, limit: u64)
    -> io::Result<Option<Carved>>                     // where does it end?
```

Then add one line to `FORMATS` in `src/scanner/formats/mod.rs`, listing the
extensions it covers. Use the existing carvers as a guide, and add a
`sample()` fixture with tests.
