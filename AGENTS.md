# Rules for AI agents working on Reclaimer

Reclaimer is a free, open-source data recovery app for macOS, Windows and
Linux, written in Rust with egui. It recovers deleted files from drives, SD
cards, USB sticks and disk images, and reads iPhones and Android phones over
a cable. Read [docs/development.md](docs/development.md) for the project
structure, tests and builds, and [docs/how-it-works.md](docs/how-it-works.md)
for how recovery works.

## Priorities

This is a learning project. In order: **Rust written correctly and
idiomatically**, then working features, then speed. When teaching and
shipping pull in different directions, prefer the clearer code and explain
the Rust concept involved.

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
`sqlite`. For example: `feat(scanner): carve WebP images`,
`fix(fs): stop on a looping exFAT cluster chain`.

Use `!` and a `BREAKING CHANGE:` footer only for changes that break saved
settings or command-line use. Commit only when the user asks.

## Interface and wording

- A native desktop utility: a gray sidebar beside the content, the system
  font, light or dark as the system is, and one blue accent kept for the
  main action, the current filter and the selection. One obvious action per
  screen, plain words instead of jargon. A new button has to earn its place.
  The design system lives in `src/ui/theme.rs`. Use its palette for both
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
