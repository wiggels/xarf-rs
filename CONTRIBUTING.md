# Contributing

Thanks for considering a contribution to `xarf-rs`. This document covers the
project conventions; if anything here is unclear, open an issue and ask.

## Development setup

```sh
# Install rustup if you haven't (https://rustup.rs/).
git clone https://github.com/wiggels/xarf-rs
cd xarf-rs

# Confirm the toolchain is installed and the test suite is green.
cargo test
```

The crate targets the **2024 edition** with an MSRV of **1.86**. The
floor is driven by transitive deps (`icu_*` via `idna`); edition 2024
itself only requires 1.85. CI verifies the crate still builds on 1.86,
so don't reach for newer features — like let-chains (1.88) or
`Cell::update` (1.88) — without bumping the MSRV (a breaking change for
downstream consumers).

## Project layout

```txt
src/
  lib.rs          Re-exports and the crate documentation.
  options.rs      Options (strict, show_missing_optional).
  error.rs        XarfError, ValidationError, ValidationWarning, ValidationInfo.
  model.rs        Report, Contact, Evidence, Category.
  parser.rs       parse, parse_value, parse_with_options, ParseResult.
  validator.rs    validate, ValidationResult.
  generator.rs    ReportBuilder, create_report, HashAlgorithm.
  v3_compat.rs    is_v3_report, convert_v3_to_v4.
  schemas.rs      Embedded JSON Schemas and the validators compiled from them.

examples/         Runnable programs: lint, build, v3.
tests/            Integration, snapshot, property, differential, and perf-budget tests.
benches/          Criterion benchmarks.
schemas/v4/       Bundled XARF v4 JSON Schemas (included via `include_str!`).
.github/          CI, release, audit, semver, coverage, dependabot configs.
```

## Pull request checklist

Before opening a PR, run locally:

```sh
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test --locked                 # includes doctests and the README examples
cargo test --release --test perf_budgets -- --nocapture
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features
```

The same checks run in CI. PRs need every one of them green to merge.

### Commit messages

Use [Conventional Commits](https://www.conventionalcommits.org/). `release-plz`
parses commit messages to generate changelog entries and version bumps, so:

* `feat: ...` → minor bump, listed under "Added"
* `fix: ...` → patch bump, listed under "Fixed"
* `perf: ...` → patch bump, listed under "Performance"
* `docs: ...` → no version change, listed under "Documentation"
* `chore: ...` / `ci: ...` → no version change, skipped from changelog
* `feat!: ...` / `fix!: ...`, or `BREAKING CHANGE:` in the body → breaking;
  a minor bump while the crate is 0.x

### Snapshot tests

We use [`insta`](https://insta.rs/) for snapshot tests of error output,
v3 conversion shape, and the typed `Report` layout. When you change
something that affects output, expect a snapshot to fail. Review the diff
in your terminal, decide whether the change is intentional, and accept it:

```sh
cargo install cargo-insta   # one time
cargo insta review          # walks each pending snapshot interactively
```

The accepted `.snap` files get committed alongside the code change.

### Property and differential tests

`tests/properties.rs` uses [`proptest`](https://proptest-rs.github.io/proptest/)
to throw arbitrary JSON and corrupted samples at the crate. If it finds a
failure it writes the case to `tests/properties.proptest-regressions`;
commit that file with the fix so the case stays covered. To dig harder
than the default:

```sh
PROPTEST_CASES=50000 cargo test --release --test properties
```

`tests/differential.rs` holds `validate` to the verdict of the spec's
master schema. `validate` does not run the master schema for known types
(it dispatches to a per-type validator, which is several times faster), so
any change to that dispatch or to the bundled schemas has to keep this
test green.

### Documentation

Every public item is documented (`#![warn(missing_docs)]`, and CI builds
docs with `-D warnings`). Examples in doc comments and in `README.md` are
compiled and run by `cargo test`, so keep them complete and correct
rather than marking them `ignore`.

### Benchmarks

The repo has three layers of perf regression defense:

1. **`tests/perf_budgets.rs`** — wall-clock budgets enforced by `cargo test`.
   Catastrophic regressions fail there.
2. **`benches/xarf.rs`** — criterion micro-benchmarks. Run locally with
   `cargo bench --bench xarf -- --save-baseline main` before changes,
   then `cargo bench --bench xarf -- --baseline main` after to compare.
3. **CI bench workflow** — runs against `main` on every PR and fails the
   build if anything regresses by more than 10%.

If you're optimising, please include before/after criterion output in the
PR description.

## Release process

Releases are automated via [`release-plz`](https://release-plz.dev/). The
flow:

1. Commits land on `main` using Conventional Commits.
2. `release-plz` opens a "Release v0.x.y" PR with a version bump and a
   draft changelog entry. The maintainer reviews and merges it.
3. The merge triggers `release-plz release`, which tags the commit,
   publishes to crates.io, and creates a GitHub Release.

Don't bump versions or write `CHANGELOG.md` entries by hand — let
release-plz manage them. If a version bump needs manual adjustment
(e.g. you want to skip a planned 0.x.0 and go straight to 1.0.0), do it
on the release PR, not in a separate commit.

## License

By contributing, you agree that your contributions will be licensed under
the same MIT licence that covers the rest of the project.
