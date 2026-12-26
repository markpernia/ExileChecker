# RuneRunner 1.1.2 · Release review

## Release privacy

Earlier Windows binaries included the builder's profile path. Keep those
copies private. The release script now remaps local source paths, and
packaging rejects common Windows profile paths and known build directories
in the executable. This check covers common path leaks, not all metadata.
Distribute only reviewed artifacts. Never archive a working directory,
Git metadata, or build caches as a release.

## Release notes

- Cards follow the measured height of each reward. Mixed single-line and
  wrapped rows can appear in any order. One visible row needs a full recipe.
- When symbols match several recipes, local Windows English OCR checks the
  reward text. A confirmed match determines the name, price and target.
  Unresolved equipment pairs share one representative icon.
- Stacked currencies reuse base artwork with II and III tier indicators.
  The single Windows archive includes 188 item icons.
- Use Ctrl + Alt + Left Click again after scrolling or a missed opening.
  Esc, W/A/S/D, scrolling and focus changes dismiss the overlay.

## Capture policy

The [Grinding Gear Games overlay policy](https://www.pathofexile.com/developer/docs#thirdparty)
limits screen reads to one per manual key press and requires user awareness.
RuneRunner now uses one mapped frame per manual activation. While cards
are visible, releasing a mouse button or toggling the pin can request one
list check. There are no opening retries, delayed second captures, scroll
captures or background scans. Price age timers redraw local data only.
Use Esc to clear results and the shortcut to refresh. This is a conservative
implementation choice. It does not establish GGG approval or eliminate
account risk. Review the [Terms of Use](https://www.pathofexile.com/legal/terms-of-use-and-privacy-policy)
before use.

## Review scope

- This is a focused release check of input, capture, packaging, versioning
  and dependencies. It does not cover every code path or Windows drivers.
- The game identity check uses title and executable basename plus foreground
  and visibility checks. It is not a publisher signature check. Process
  handles request limited query access only. The app does not open the game
  for memory access, intercept packets, inject code or send game commands.
- Raw Input is registered while the game is focused. Input is interpreted
  immediately without translating typed text. The application stores no key
  history, screenshots, clipboard contents or account credentials. Neither
  capture nor networking is scheduled while idle. There is no analytics or
  update service. These conclusions come from source review, not packet tracing.
- The capture worker checks dimensions, pitch, slice lengths and focus.
  It unmaps the texture before handing row data to the UI, then closes
  the capture session and frame pool. Graphics resources can remain in
  Windows or driver memory. No secure memory erasure is claimed.
- Windows callbacks keep handle ownership on the UI thread. The optional
  sign-in command writes only the current user's Run value. No administrator
  privileges, service or scheduled task are needed. Never run as administrator.
- Online pricing sends the league and category to fixed HTTPS endpoints
  at poe.ninja. Redirects and environment proxy discovery are disabled.
  Responses are limited to 32 KiB of headers and 2 MiB of body. Invalid
  league names, duplicate IDs and invalid conversion rates are rejected.
  No image URLs in responses are followed. Online mode remains opt-in.
  The private build connects directly and lacks a public contact. See
  [poe.ninja's guidance](https://poe.ninja/docs/api) before distribution.
- Settings, cache and optional images are local files in user-writable
  folders. Local access is trusted. Read limits protect against oversized
  files but do not protect against a compromised Windows account.

## Dependency and artifact checks

Cargo-audit 0.23.0 ran against RustSec advisory-db revision bc59f0e.
It loaded 1,691 advisories, scanned 59 lockfile entries and reported no
findings. This is a snapshot. Recheck with a refreshed database after updates.
The package includes the Cargo license inventory for Windows and the MIT
reference license. Review upstream notices, especially the multi-license
AWS-LC components, Unicode data and root certificates, before any redistribution.
There is no public publishing step. The CI definition is for local source
verification on Windows runners and has not been run on GitHub in this review.

## Release checks

The local Windows GNU x64 build passed formatting, Clippy with warnings
denied, and 42 standard tests. On 1.1.0 five additional checks passed for the 33
rune samples, screenshot recognition across resolutions, native overlay
behavior, rendered Ward and Mind labels, and Windows OCR on a saved
game screenshot. These checks cover known examples. They cannot guarantee
recognition on every live encounter, UI language, or display configuration.

## Installation and verification

Extract the ZIP into a user-owned folder. Run RuneRunner.exe once. The
tray icon opens Settings. User preferences and market data are stored
separately under %LOCALAPPDATA%\RuneRunner. The ZIP excludes settings, market
data, test images and signing keys. The repository and ZIP contain third-party
game artwork. Check redistribution rights before publishing either. Disable optional sign-in
launch before moving or uninstalling the app. Exit from the tray first.

Verify the archive and extracted executable with Get-FileHash -Algorithm
SHA256 against the separate checksum file. Checksums detect accidental
changes when the reference is trusted. They do not authenticate the publisher.
The build is unsigned. No certificate was generated.
