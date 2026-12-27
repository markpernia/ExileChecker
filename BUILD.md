# Building and testing ExileChecker

Use a Windows developer shell with Rust stable MSVC, Visual Studio C++
Build Tools and the Windows SDK resource compiler (rc.exe on PATH).

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
./scripts/build-release.ps1
./scripts/smoke.ps1
./scripts/package.ps1
```

The smoke test needs an interactive Windows desktop with Explorer running.
It starts the release build twice, measures idle usage and requests shutdown
of its own window. To check the menu manually, enable diagnostics, exit,
relaunch, check the selection persisted, open About and disable diagnostics.

For this workspace without MSVC, use the local LLVM-MinGW toolchain with
the separate stable-x86_64-pc-windows-gnu host toolchain and Clippy:

```powershell
./scripts/build-local.ps1 -Test
./scripts/smoke.ps1 -Exe "$PWD\ExileChecker.exe"
./scripts/package.ps1 -Platform x86_64-pc-windows-gnu
```

The LLVM-MinGW directory is under target and will be removed by cargo clean. To restore
it, extract the x86_64 UCRT archive from the upstream LLVM-MinGW 20261215
release under target after checking its published SHA-256 digest.
Test the packaged executable beside its bundled `icons` directory.

For dependency checks run `cargo audit` with cargo-audit installed. The
Windows CI workflow performs this check on pushes and pull requests.

## Publishing a Windows release

1. Update the version in `crates/app/Cargo.toml`, refresh `Cargo.lock` with
   `cargo check` and update the version and verification details in `REVIEW.md`.
   Write player-facing notes in `release-notes/v<version>.md`, for example
   [v1.2.0-dev.14.8](release-notes/v1.2.0-dev.14.8.md).
   Check artwork permissions and the distribution notes before publishing.
2. Push the reviewed changes to `main`. Wait for **Windows checks** to pass.
3. In GitHub, choose **Actions → Release ExileChecker → Run workflow** on
   `main`. Alternatively, push a matching Git tag such as `v1.2.0`.
   Use one method per version. A regular branch push never publishes a release.

The workflow builds the selected commit, checks dependencies, verifies the
Windows package and publishes the ZIP and SHA-256 file. GitHub displays the
same notes included in the ZIP as `RELEASE_NOTES.md`.
After publication, the workflow verifies the ZIP link and updates the download
button in `README.md` on `main`. This includes prereleases. Keep the button's
alt text intact so the workflow can locate it.
It uses the repository's built-in token. Versions containing a prerelease
suffix such as `-dev.14.7` become prereleases. Stable releases become Latest.
Pushing a notes correction to `main` updates the current version's published
description only. Existing downloads and tags stay unchanged.
For a failed tag build, retry the
original workflow run. If a fix requires a new commit, use a new version.



### Reproducing the screenshot and desktop checks

Run ./scripts/fixtures.ps1 to prepare the four public reference screenshots
from [PathOfExpedition2](https://github.com/iulicafarafrica/PathOfExpedition2/tree/main/docs/screenshots).
The script verifies their hashes and writes test inputs to target/fixtures.
These files are excluded from the build. With the Windows toolchain configured,
run the following from the project root on an interactive Windows desktop.

```powershell
cargo test --locked screenshots -- --ignored
cargo test --locked desktop_integration -- --ignored
./scripts/benchmark.ps1 -Samples 3
```

The first test covers two positive and two negative screenshots at original
size and five rescaled sizes. The desktop check renders one reference image
in a temporary window, captures it via WGC, checks 39 names and recommendations across 11 rows, and verifies
overlay position, focus and mouse hit testing without sending game input.
The benchmark runs the same temporary 1920 × 1080 fixture in an optimized
test binary. It reports recognition, first paint, closure and peak working
set for each run. Run it from a configured build shell with Explorer active.


## Rune catalog and testing

The executable includes 33 names and 25,344 bytes of contrast descriptors.
The worker estimates local paper brightness, extracts each glyph and compares
its centered contrast histogram with three reference crops per name. For
uncertain alignments it tries small sub-cell shifts. If any glyph remains
unreadable, it tests up to six shared horizontal offsets on the same
frame. It stops once all glyphs pass. For remaining gaps, it checks the
glyph frame edges and small vertical shifts. These corrections must agree
with readable glyphs and produce a complete catalog recipe.
A match needs a score
of at least 0.48 and a lead of at least 0.05 over the next distinct name
at that alignment. These similarity scores are not probabilities.

The catalog and test labels use the [PathOfExpedition2 reference data](https://github.com/iulicafarafrica/PathOfExpedition2/tree/main/src-tauri/resources/data).
See [the reference license](REFERENCE-LICENSE.txt). Game artwork belongs to
its respective owners. Original samples are excluded from the executable.
The developer-only catalog script verifies the sample hashes against
scripts/catalog.txt. Python and Pillow are unnecessary for normal builds.

To regenerate the feature data with Python 3 and Pillow 13 installed,
run the following from the workspace root with a configured Rust toolchain.

```powershell
python scripts/descriptors.py
cargo test --locked catalog_samples -- --ignored
```

This checks all 33 samples under simulated contrast using the same source
material as the catalog. The two positive gameplay screenshots provide
61 separately labeled slots across 19 names. Scaled copies test layout
sensitivity but are not independent encounters. The labels in labels.txt
follow screenshot row order, with the seven-row fixture first. The samples
cover two to four icons per row. Longer rows up to ten slots are supported
by the geometry code but have not been verified in gameplay screenshots.

## Local icon import

The standard package includes the 188 tracked PNGs listed in
`icons/bundled.txt`. A clean checkout contains all required artwork.
Packaging fails if a listed file is missing. To add a new release icon,
verify its name in `icons/item-names.txt`, add it to the manifest and
explicitly stage that PNG with `git add -f`. Other local PNGs stay ignored.

To import a local download, place the folder containing `index.csv` and
its images at `poe2_item_icons` in the project root. With Python and Pillow
installed, run `python scripts/import-icons.py` from that directory's parent.
The importer preserves the originals and existing icons. Review
`target/icon-coverage.csv` for unmatched filenames. The report counts
exact file matches before the overlay applies shared currency artwork.
