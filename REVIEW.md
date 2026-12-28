# ExileChecker 1.3.0 · Stable release

This Windows x64 package includes Rune Assistant, Item Inspector and optional Live asks. The executable has no Windows Authenticode signature. This release is intended for personal use. See [README.md](README.md) for controls, privacy settings and removal instructions.

## What changed

- Rune Assistant and Item Inspector share display and secondary currency preferences. Stacks use the unrounded total.
- Seller rows retain the original ask. Mixed-currency summaries require a fresh conversion for every displayed row.
- The release includes 188 local item icons. See [the release notes](RELEASE_NOTES.md) for controls and upgrade instructions.

## Verification scope

Local Windows checks covered formatting, Clippy, 126 standard tests and the release build path scan. The currency tests include 80 combinations of preferences and rate availability. Separate checks used saved market data, game screenshots, native controls and offscreen overlays. Live trade searches and a published upgrade were outside this verification run. The tests do not establish coverage for all items, languages or game versions.

The ZIP includes the executable, player guide, this note, third-party notices, dependency inventory and the icon set. Keep the icons folder beside the executable. Settings, caches, test screenshots and account details are excluded. Compare the ZIP and extracted executable against the separate SHA-256 file. A checksum can detect a changed file when the reference is trusted. It does not authenticate the publisher.

## Limits and third-party services

Online estimates use poe.ninja. Live asks sends equipment search criteria to an undocumented PoE Trade service. Neither service is required for offline rune recommendations. Trade availability and rate limits may change. Approval from Grinding Gear Games has not been established. Review the [developer policy](https://www.pathofexile.com/developer/docs) before enabling online features.

Before redistributing any build, review artwork permissions, third-party notices, [poe.ninja contact guidance](https://poe.ninja/docs/api), dependency advisories and the current game rules. The automated dependency audit does not replace an independent security review.
