# ExileChecker 1.3.1 · Stable release

This Windows x64 package includes Rune Assistant, Item Inspector and optional Live asks. The executable has no Windows Authenticode signature. This release is intended for personal use. See [README.md](README.md) for controls, privacy settings and removal instructions.

## What changed

- Rune Assistant can restart capture after an idle period or focus change without losing the Windows runtime used by subsequent checks.
- Detection handles narrow dark dividers between rune icons and reward text in stacked rows, including consecutive eight-rune recipes.
- The package includes 188 local item icons and update instructions in `RELEASE_NOTES.md`.

## Verification scope

Local Windows checks covered formatting, Clippy, 126 standard tests and the release build path scan. Separate regression checks covered 24 graphics initializations across 12 worker restarts, saved game screenshots and mixed single-line and stacked reward layouts. These checks do not establish coverage for every display or game version.

The ZIP includes the executable, player guide, this note, third-party notices, dependency inventory and the icon set. Keep the icons folder beside the executable. Settings, caches, test screenshots and account details are excluded. Compare the ZIP and extracted executable against the separate SHA-256 file. A checksum can detect a changed file when the reference is trusted. It does not authenticate the publisher.

## Limits and third-party services

Online estimates use poe.ninja. Live asks sends equipment search criteria to an undocumented PoE Trade service. Neither service is required for offline rune recommendations. Trade availability and rate limits may change. Approval from Grinding Gear Games has not been established. Review the [developer policy](https://www.pathofexile.com/developer/docs) before enabling online features.

Before redistributing any build, review artwork permissions, third-party notices, [poe.ninja contact guidance](https://poe.ninja/docs/api), dependency advisories and the current game rules. The automated dependency audit does not replace an independent security review.
