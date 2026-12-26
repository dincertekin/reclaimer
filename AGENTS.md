# Rules for AI agents working on Reclaimer

Reclaimer is a free, open-source data recovery app for macOS, Windows and
Linux, written in Rust with egui. It recovers deleted files from drives, SD
cards, USB sticks and disk images, and reads iPhones and Android phones over
a cable. Read [docs/development.md](docs/development.md) for the project
structure, tests and builds, and [docs/how-it-works.md](docs/how-it-works.md)
for how recovery works.

## Priorities

In order: **the safety of the user's data**, then code any Rust developer can
follow, then features, then speed. Prefer the clearer code over the cleverer
or shorter one.

## Safety of the user's data

These rules matter more than anything else:

- **Never write to a source being scanned.** Drives, cards, images and
  phones are opened read-only. Don't add any code path that could write to
  them, and keep the check that refuses to save onto the scanned drive.
- **Everything stays on the user's computer.** No network calls except to a
  phone over USB. No telemetry, analytics, crash uploads or update checks.
- **Be honest about results.** Mark files Intact or Partial correctly. Don't
  report files that still exist as recovered.

## Rust

- Follow the [Rust Style Guide](https://doc.rust-lang.org/style-guide/):
  `cargo fmt` with its default settings has the last word, so don't add a
  `rustfmt.toml` or align code by hand. Break long strings with `\`, because
  rustfmt skips code it can't fit.
- Name things in full (`palette`, `format_size`), not `c` or `fmt_size`. Short
  names are fine in a closure or a few lines of parsing.
- Import by name. No `use module::*`, except `use super::*` in tests.
- `recovery/` runs scans and knows nothing about egui; `ui/` only shows them.
- Treat everything read from a disk, image or phone as **untrusted and
  possibly corrupt**. Parsers must return `Err` or `None` on bad data and
  must not panic: no `unwrap()`, `expect()` or unchecked indexing on values
  that come from disk. Use `get()`, `checked_add` and `checked_mul`, and
  bound every length and count against the source size.
- Keep `unsafe` to OS and FFI calls (`source/drives/*`, thumbnails). Give
  every `unsafe` block a `// SAFETY:` comment.
- Use explicit numeric types. Write `1.0_f32`, not `1.0`, where egui expects
  `f32`.
- Keep modules small and focused. Avoid premature abstraction: no traits or
  generics until there is a second real user.
- Comments explain *why*, not *what*.
- Ask before adding a dependency. Prefer the standard library or the crates
  already in `Cargo.toml`.

## Before every commit

```bash
cargo fmt
cargo test
cargo clippy --all-targets          # must be clean, no warnings
cargo doc --no-deps                 # no warnings either
```

If you change Windows-only or Linux-only code, also run the cross-check from
[docs/development.md](docs/development.md#releasing). Add tests for new
behaviour. Formats and file systems are tested against fixtures made by
independent tools, never by Reclaimer itself. After changing a parser, run
`FUZZ_N=5000 cargo test never_panic`.

## Commits: Conventional Commits

Write commit messages as `type(scope): summary`. The scope is optional. The
summary is lowercase, short, and has no final period.

| Type | For |
|------|-----|
| `feat` | a new capability users can see |
| `fix` | a bug fix |
| `perf` | faster or smaller, same behaviour |
| `refactor` | restructuring with no change in behaviour |
| `test` | tests and fixtures only |
| `docs` | README, docs/, comments |
| `build` | Cargo.toml, build.rs, packaging/ |
| `ci` | .github/workflows |
| `chore` | anything else (gitignore, tooling) |

Scopes are the module names: `fs`, `scanner`, `phone`, `source`, `ui`,
`sqlite`, `recovery`. For example: `feat(scanner): carve WebP images`,
`fix(fs): stop on a looping exFAT cluster chain`.

Use `!` and a `BREAKING CHANGE:` footer only for changes that break saved
settings or command-line use. Commit only when the user asks.

## Interface and wording

- One design of our own on every system, light or dark as the system is. The
  drive is the centre of it: a map of squares that fill in as a scan runs.
  Blue means intact and is also the accent, for the main action, the current
  filter and the selection; amber means partial. The map must be true: a
  square is coloured only where a file's content really is. Only the window
  frame, the font and the name of the file manager follow the system.
  One obvious action per screen, plain words instead of jargon. A new button
  has to earn its place.
  Text is the system's own font, in the five sizes of `theme/fonts.rs`, the
  same on every system and never smaller than 13.
  The design system lives in `src/ui/theme/`. Use its palette for both
  appearances, and don't add one-off colours or sizes.
- In the UI, README and docs, never promise what's impossible. Deleted files
  on iPhone and modern Android internal storage are encrypted and gone, and
  TRIM erases deleted files on SSDs. Say what *can* be recovered instead.

## Reference books

`books/` holds file system and forensics books (for example *File System
Forensic Analysis* by Brian Carrier). It's git-ignored and only for you to
consult. Look there before implementing or changing a file system parser or
carver. Don't copy passages from the books into code, comments or docs:
write things in your own words and cite the on-disk specification instead.
