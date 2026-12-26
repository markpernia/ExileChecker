# RuneRunner 1.1.0

Personal Windows build. RuneRunner is an independent project with no
affiliation with or endorsement by Grinding Gear Games. See [the review](REVIEW.md)
for policy limitations and local checks. This build is unsigned.

Launch RuneRunner.exe as a normal user on Windows x64. Open the diamond icon
in the system tray to check game detection, pick a shortcut or exit. A second
launch exits silently. Use a windowed or borderless PoE2 client.

## Automatic Runeshape recognition

Hold **Ctrl + Alt** and left-click the control that opens Runeshape Combinations.
RuneRunner remembers the modifiers at mouse-down and schedules one frame
on release. **Settings → Hotkeys → Opening delay** controls when the mouse
shortcut reads the first frame. The default is 425 ms. Choose 100 or
250 ms for quicker opening, or 600 ms for a slow animation. Ctrl + F8 and
refreshing visible cards skip the opening delay.
Repeat the shortcut with the list open to refresh. You can release both keys
after clicking. The previous Ctrl + Left Click setting automatically uses
the new combination. Ctrl + F8 and Ctrl + Middle Click remain available.
RuneRunner leaves all game input intact, including Esc.

Each row has a dark, gold-edged card. Direct2D and DirectWrite render
the cards in a transparent, click-through window with a GDI fallback.
The default value view compares the detected rows in place.

| Label | Meaning |
| --- | --- |
| BEST | Highest fresh, unambiguous stack value at or above the minimum. The first row wins an exact tie. |
| TAKE | Another qualifying reward, or a starred personal target even below the minimum. With pricing off, fixed matches are marked TAKE. |
| SKIP | Below minimum, or no useful local match. |
| — | No reliable value decision. Check the game text for random or shared combinations. |

The right column shows the current stack price and age since the older of
the quote and conversion rate was fetched or revalidated. A gold orb with
three beads indicates Exalted, an ivory diamond orb Divine. These icons are
drawn locally. A tilde marks a potential upgrade price, which never competes
with current rewards. The gold right edge marks a fresh qualifying reward
worth at least **100 ex** by default. Change it in **Market prices → High-value
highlight**. The minimum starts at zero, so every fresh priced match
qualifies until you set a floor. A stale price never earns BEST or a highlight.

Select **Settings → Recommendations → Detailed planner** for the previous
planning labels and longer hints.
Choose **Show rune names only** in the tray to see the individual names
in their original order.
Unknown preserves the position of a weak or ambiguous match. Labels use
the available space to the right or left. On narrow windows they can cover
part of the reward text. Press Esc or switch windows to dismiss.

When multiple recipes have the same symbols, RuneRunner reads only their
English reward labels using local Windows OCR. It checks the name, quantity
and level against the candidates for that row. Only a single matching
candidate can receive a price or target star. If Windows English OCR is
unavailable or the label is unclear, the overlay keeps the possible rewards.
The image strips and OCR text stay in memory and are discarded after the scan.
For unresolved unique equipment pairs, the first available icon represents
the pair. Both names remain visible. A confirmed match uses its own icon.
The tray option **Hide on Ctrl release** restores hold-to-show behavior.
While the list is visible, **Ctrl + F9** toggles a pin. A diamond before
the first label marks the pin. It keeps results visible after Ctrl release
even in hold-to-show mode. Release Alt before using this shortcut.
Dismissal, a fresh activation, focus loss or a detected list change
clears the pin. A changed list gets fresh recommendations.

## Settings window

Right-click the tray diamond and choose **Settings…**. Select a category
to change a preference. Changes save immediately. Closing the window
leaves RuneRunner in the tray.

| Category | Controls |
| --- | --- |
| General | Optional launch at Windows sign-in, open settings at launch, minimize to tray, English or Spanish overlay prompts |
| Hotkeys | Activation and refresh, pin with Ctrl + F9 or Ctrl + F10 or disable it, optional Ctrl + F11 or Ctrl + End in addition to Esc |
| Overlay | Opacity, scale, preferred side and names only |
| Recommendations | Chase targets, danger preferences and detailed planner |
| Market prices | League, currency, minimum, high-value highlight and connection mode |
| Privacy | Offline choices and local diagnostic logging |
| About | Version, attribution and reference license |

Item and rune names and the settings interface stay in English. Danger
highlighting only changes the display. Preferred placement falls back to
available space. Sign-in launch is off by default. Enabling it sets the
RuneRunner value in the current user's Windows Run key for this executable.
Disable it before moving the executable. Display preferences live in
%LOCALAPPDATA%\RuneRunner\display.json.

## Capture behavior

The list's close button dismisses labels immediately when its position
matches the detected panel. Other clicks during an active scan or overlay
can request one check 100 ms after release. Pinning can also request one
frame. Overlapping requests are combined. Esc, W/A/S/D and focus loss
dismiss without capturing, including when pinned. Movement keys apply
regardless of the game's control mode. Clicking a rune leaves the overlay
up if the list stays open.
Scrolling clears the cards. Repeat the shortcut after scrolling or if the
opening animation obscures a reward. Status messages expire
after 2.2 seconds in the default mode.


Manual activations and refreshes each use at most one frame. Alignment
correction and reward OCR reuse that frame. No background polling runs.
The existing overlay remains visible during a manual refresh and
identical cards at the same position skip repainting.
The worker reuses the game window identity while focused, closing the capture
session after each request. Quote age updates repaint cached results without
starting a capture or making network requests.
Status banners appear at the bottom center of the game window, above the HUD.
Windows may briefly show a capture border. No Runeshape list found means
the captured frame did not contain enough matching rows. The detector
accepts a single complete row only when the glyphs match a catalog recipe.
Each card follows its own parchment boundaries. A wrapped reward gets
a taller card with the same icon and text scale as a single-line reward.
Occlusion, very dark UI, HDR and changed layouts may reduce detection.
Capture unavailable means no usable frame arrived. Use a visible window
with Windows Graphics Capture support and a Direct3D 11 hardware device.

## Local item icons

The compact cards accept PNGs in the icons folder next to RuneRunner.exe.
Restart the app after changing icons. Use the English reward name without
the stack count, for example `Divine Orb.png`, `Exalted Orb.png` or
`Artificer's Orb.png`. Case, spaces, hyphens and underscores are ignored.
Items with level suffixes share the base icon. The two display currencies
also use these files beside the price. Each PNG can be up to 512 × 512
pixels and 512 KiB, with a combined decoded budget of 12 MiB. Missing or
invalid files leave the built-in currency markers and text available.

The overlay draws II for Greater and III for Perfect in the lower-right
corner of tiered currency icons. Exalted, Chaos, Augmentation, Regal and
Transmutation orbs share base artwork. An unmarked Greater Regal or
Greater Transmutation image can supply missing base artwork. Jeweller's
Orbs retain their distinct images. Use images without baked-in numerals.

To import a local download, place the folder containing `index.csv` and
its images at `poe2_item_icons` in the project root. With Python and Pillow
installed, run `python scripts/import-icons.py` from that directory's parent.
The importer preserves the originals and existing icons. Review
`target/icon-coverage.csv` for unmatched filenames. The report counts
exact file matches before the overlay applies shared currency artwork.

## Detailed planner

Open **Chase targets** in the tray. Choose a category, then toggle a reward.
The number beside the category counts selected targets. A star marks a
submenu containing a selection. Different quantities are separate targets.
Clear all removes all priorities. Restore defaults selects Mirror of Kalandra,
10× Divine Orb, and the Boons of Medved, Olroth, Uhtred and Vorana.

The planner compares rune counts regardless of order. Two copies of a
rune require two slots. An extension must contain every rune already in
the row, including duplicates. The nearest selected extension takes priority.
Otherwise the overlay suggests a short compatible extension. The progress
fraction counts filled slots. Long lists of missing runes are summarized.

| Label | Meaning |
| --- | --- |
| KEEP | The recipe matches. A star marks a selected reward. |
| CHASE | The row can extend to a selected target or has a possible extension without an exact reward. |
| SPREAD | A rune in the row is favored for propagation. Check any accompanying warning. |
| CHECK | Multiple rewards share this rune combination, or the result is random. Verify the game text. |
| SKIP | No match, extension or favored propagation was found in the local catalog. |
| Uncertain rune | At least one icon was unreadable. No recommendation is given. |

Danger adds the reference ratings for all slots, including duplicates.
The denominator is five times the number of slots. These are community
heuristics. They do not model your character or guarantee an outcome.
The planner works offline by default. It never clicks, selects or modifies runes.

The local tables come from the [PathOfExpedition2 recipe catalog](https://github.com/iulicafarafrica/PathOfExpedition2/blob/main/src-tauri/resources/data/recipes.json)
and [rune traits](https://github.com/iulicafarafrica/PathOfExpedition2/blob/main/src-tauri/resources/data/runes.json).
They include 324 recipes. Krillson's Bay Key requires Bait Rune, absent from
the recognition catalog, so 323 recipes are available. The catalog is a
snapshot and can become outdated after game changes. See REFERENCE-LICENSE.txt.

## Optional market prices

Open **Market prices → Online · poe.ninja** in the tray to fetch the
league list and six PoE2 exchange categories in the background. The first
league returned is the automatic choice. Check the league in the menu
and select another if needed. **Cached only** reuses saved data offline.
**Off** hides prices and disables market ranking.

Automatic display uses Exalted Orbs below one Divine Orb and Divine Orbs
otherwise. Estimates include the recipe quantity. A ↓ marks a reward below
the chosen **Minimum reward value** in Exalted Orbs. A low value can change
KEEP to SKIP or CHASE. Selected targets and propagation take priority.
Prices also help rank compatible extensions. Random and ambiguous outcomes
get no price. Missing quotes show N/A for fixed rewards. Stale estimates
are labeled and excluded from decisions. Prices are estimates, not offers.

Online mode checks for missing or expired data on market setting changes
and recommendation shortcuts. There is no idle refresh. Successful responses
are reused for at least an hour. Failures delay retries until a later action.
Preferences and normalized prices are stored in market.json and prices.json
under %LOCALAPPDATA%\RuneRunner.

This personal build sends HTTPS requests directly to poe.ninja with an app
identifier, league and category. It includes no personal contact. Before
distribution, add a caching backend and contact as described in the
[poe.ninja API guidelines](https://poe.ninja/docs/api).

## Privacy and resources

RuneRunner checks the foreground title and executable name. While a matching
game is focused, it registers Windows Raw Input. A shortcut starts the graphics
worker. The worker retires ten seconds after dismissal if still idle.
Focus loss unregisters input, hides the overlay,
cancels any pending result and retires the worker. The shortcut starts recognition and
input-triggered checks only run while the overlay is active. There is no
desktop fallback, continuous capture,
input injection, process memory reading or telemetry. Only online pricing uses the network.
No raw input or screenshots are saved. Only layout coordinates, rune matches and status reach the overlay. The graphics driver may retain memory after a focus change.

## Settings and diagnostics

The menu saves preferences in %LOCALAPPDATA%\RuneRunner\settings.toml.
Older files remain valid and use the six default targets. Here is an
example with two explicit targets. Use the tray menu to write preferences.

```toml
diagnostics = false
shortcut = "Ctrl + Alt + Left Click"
hide_on_release = false
names_only = false
targets = ["10× Divine Orb", "Mirror of Kalandra"]
```

The other exact shortcut values are "Ctrl + Middle Click" and "Ctrl + F8".
Rename a malformed settings file to reset preferences before relaunching.
When enabled, events.log in that folder contains Unix timestamps and
lifecycle events. It starts over at approximately 64 KiB. Turning logging off
leaves the existing log on disk.

## Build and verification

Use a Windows developer shell with Rust stable MSVC, Visual Studio C++
Build Tools and the Windows SDK resource compiler (rc.exe on PATH).

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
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
./scripts/smoke.ps1 -Exe "$PWD\RuneRunner.exe"
./scripts/package.ps1 -Platform x86_64-pc-windows-gnu
# Optional personal archive containing the local catalog icons
./scripts/package.ps1 -Platform x86_64-pc-windows-gnu -Personal
```

The LLVM-MinGW directory is under target and will be removed by cargo clean. To restore
it, extract the x86_64 UCRT archive from the upstream LLVM-MinGW 20261215
release under target after checking its published SHA-256 digest.
Only RuneRunner.exe is needed to run the application.

For dependency checks run `cargo audit` with cargo-audit installed. The
Windows CI workflow performs this check on pushes and pull requests.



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



