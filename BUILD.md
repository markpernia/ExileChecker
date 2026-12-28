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

Release runs require Microsoft Defender with real-time protection, archive
scanning and definitions at most one day old. Before uploading the package,
the Windows job checks the staged executable, staging folder and final ZIP.
It checks the hashes before and after scanning and requires matching scan
completion events. A detection or an unverified scan blocks signing. Inspect
Protection history and the Defender Operational log if this step fails.

To repeat the check locally, use the exact staging directory created by
`scripts/package.ps1` for the package under review. For example, with
`$staging` set to that directory, run
`./scripts/scan-release.ps1 -Staging $staging -Version 1.3.2`.
Local packaging alone does not run this check.

Configure the release environment under [Update verification](#update-verification)
before the first signed release. Missing or mismatched keys stop publication.

1. Update the version in `crates/app/Cargo.toml`, refresh `Cargo.lock` with
   `cargo check` and update the version and verification details in `REVIEW.md`.
   Write player-facing notes in `release-notes/v<version>.md`, for example
   [v1.2.0](release-notes/v1.2.0.md).
   Check artwork permissions and the distribution notes before publishing.
2. Push the reviewed changes to `main`. Wait for **Windows checks** to pass.
3. In GitHub, choose **Actions → Release ExileChecker → Run workflow** on
   `main`. Alternatively, push a matching Git tag such as `v1.2.0` on a commit
   already merged into `main`.
   Use one method per version. A regular branch push never publishes a release.

The workflow builds the selected commit, checks dependencies, verifies the
Windows package and publishes the ZIP, SHA-256 file and detached signature. GitHub displays the
same notes included in the ZIP as `RELEASE_NOTES.md`.
After publication, the workflow downloads and compares all three assets before updating the download
button in `README.md` on `main`. This includes prereleases. Keep the button's
alt text intact so the workflow can locate it.
It uses the repository's built-in token. Versions containing a prerelease
suffix such as `-dev.15.6` become prereleases. Stable releases become Latest.
Pushing a notes correction to `main` updates the current version's published
description only. Existing downloads and tags stay unchanged.
For a failed tag build, retry the original workflow run. If a fix requires
a new commit, use a new version.

## Actions storage and run history

Branch and pull request checks do not upload packages. **Clean up Actions**
runs after successful Windows checks, releases and release note updates.
It removes temporary `windows-x64` and `update-signature` artifacts from
successful releases. To run it manually, choose **Actions → Clean up Actions
→ Run workflow** on main.

Cleanup keeps the latest successful run per workflow across all branches.
It deletes older completed runs including their logs and artifacts. Active
runs and newer failures remain available until a later success replaces
them. The cleanup job retires its own previous run last. Published release
assets and tags are separate and remain available.

Both temporary uploads expire after one day even if cleanup does not run.
If a retry needs expired artifacts, rerun all jobs to generate fresh files.

## Reproducing the screenshot and desktop checks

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


## Update verification

The client uses the 32-byte Ed25519 public key in `crates/app/release-ed25519.pub`.
The matching private key must stay outside the source tree and release artifacts.
The updater expects a third release asset, `ExileChecker-<version>.sha256.sig`,
containing the 64 raw signature bytes over the exact bytes of the SHA-256 file.
Keep the two LF-terminated lines and filenames emitted by `scripts/package.ps1`.
The versioned Windows ZIP filename binds the signed digest to its release.

### One-time GitHub setup

1. Create a GitHub Actions environment named `release` in the ExileChecker
   repository. Restrict it to the protected `main` branch and reviewed version
   tags. Protect the tag namespace and require review of workflow changes.
   Enable deployment approval where available.
2. Set the **environment secret** `EXILECHECKER_SIGNING_KEY` to the single-line
   base64 encoding of the matching Ed25519 PKCS#8 private key in DER format.
   Use a trusted key-management session and pass the value directly through
   standard input to `gh secret set EXILECHECKER_SIGNING_KEY --env release --repo markpernia/ExileChecker`.
   Never paste the key into a command, issue or log. A Windows DPAPI backup is
   encrypted and cannot be used directly as the secret. Keep the original backup.
3. Check that the secret name appears under the environment. The build job and
   pull-request tests use disposable keys only. The read-only signing job
   supplies the real secret only to the Node.js signing step. The publishing
   job verifies the signature independently without the private key.

The client trusts its embedded public key. Do not generate a replacement key
for an existing client without a migration plan. Local packages remain unsigned
unless separately signed. Older unsigned releases still have readable notes.
This mechanism does not sign Windows executables with Authenticode.

Run `node --test scripts/release-sign.test.mjs` to check key mismatch,
malformed manifests, asset changes and signature tampering without secrets.

The worker stages a maximum of 32 MiB in the user's local data directory.
The version directory contains `package.zip`, `manifest.sha256` and `manifest.sig`.
The portable installer rechecks the signed manifest and ZIP digest before
shutdown. A temporary copy of the running client waits for the original
process to exit and repeats verification before unpacking. Only the executable,
packaged documents and icon files are allowed. The limit is 512 files and
64 MiB uncompressed. Keep the executable below 15 MiB.

The helper backs up affected files under `.ExileChecker-update/transaction/backup`,
replaces the executable last and checks its digest again. A new client must
signal tray readiness within 30 seconds. On failure the helper reverses the
changes and tries to restart the old client. Preserve the transaction folder
if recovery fails. This does not cover a power loss or a crash after startup.
Test from a writable, extracted release outside a checkout. After packaging,
run `cargo test --locked packaged_archive -- --ignored` with Node.js available
to check ZIP compatibility and verify a disposable signature with the Rust client.

### Isolated Windows update test

Use PowerShell 7.4 or newer, Node.js, and the local GNU build tools. Build and
package the current checkout first. Close any running ExileChecker client.
Run these commands from the repository root in an interactive Windows session.

```powershell
$fixture = pwsh -NoProfile -File ./scripts/prepare-update-test.ps1
if ($LASTEXITCODE) { throw 'Fixture build failed' }
./scripts/test-update.ps1 -Root $fixture
```

The preparation script builds a disposable predecessor in a separate target
directory. Only that copy uses a temporary public key, a lower version and
file-backed downloads. The private test key exists in memory only. The new
executable comes from the actual local ZIP. Never distribute the test client.

The desktop test uses a separate data folder, interacts with the test client's
own windows and checks refusal, tampering, installation and rollback. It checks
the executable hash, guide, settings, unrelated files and helper cleanup.
The rollback case signs a mismatched version to force startup rejection.
The disposable folders under `target/update-test-*` can be removed after testing.

For the optional network checks run
`cargo test --locked -- --ignored github_metadata_only github_checksum_redirect`
from a configured build shell. These read public release metadata and check the
signed v1.2.0 ZIP against its authenticated checksum in memory. They never install that release.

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
