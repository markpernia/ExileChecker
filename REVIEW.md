# ExileChecker 1.2.0-dev.15.6 · Personal preview

This Windows x64 package includes Rune Assistant, Item Inspector and optional Live asks. The executable has no Windows Authenticode signature. This preview is intended for personal use. See [README.md](README.md) for controls, privacy settings and removal instructions.

## What changed

- Rune Assistant retries missed opening frames automatically, including at 1920 × 1080.
- The Updates tray menu shows GitHub release notes and notification preferences. You can postpone an alert for four hours or skip a specific version.
- The release workflow now requires a signed checksum file. ExileChecker verifies updates before installation and attempts rollback if the new tray client fails to start.
- GitHub now builds the Windows ZIP, checks it for local paths and verifies its SHA-256 checksums before publishing.
- The app is now ExileChecker. See the player guide for instructions on moving your preferences.
- Drag the Item Inspector title bar to reposition the card and filter editor. Reset the position in Overlay settings.
- Item Inspector can compare individual seller asks and open filtered searches. Instant buyout is selected by default.
- Advanced item copies can show prefix, suffix, tier and roll range details. Optional pseudo filters combine supported life, mana and resistance rolls.
- Unique effects have a separate label. Fixed effects such as the minion attack speed modifier on Trenchtimbre can be matched without entering a number.
- Spirit increases on sceptres use their own trade filter. The preview includes 188 local item icons.

## Verification scope

The Windows x64 build passed formatting, Clippy, 110 standard tests and checks for common local build paths. Twenty-six additional tests were excluded from the standard run. Separate checks exercised the Windows update menu, the release notes window and extraction of the portable ZIP. The tests do not establish coverage for all items, languages or game versions.

The ZIP includes the executable, player guide, this note, third-party notices, dependency inventory and the icon set. Keep the icons folder beside the executable. Settings, caches, test screenshots and account details are excluded. Compare the ZIP and extracted executable against the separate SHA-256 file. A checksum can detect a changed file when the reference is trusted. It does not authenticate the publisher.

## Limits and third-party services

Online estimates use poe.ninja. Live asks sends equipment search criteria to an undocumented PoE Trade service. Neither service is required for offline rune recommendations. Trade availability and rate limits may change. Approval from Grinding Gear Games has not been established. Review the [developer policy](https://www.pathofexile.com/developer/docs) before enabling online features.

Keep this build private. Before distributing any build, review artwork permissions, third-party notices, [poe.ninja contact guidance](https://poe.ninja/docs/api), dependency advisories and the current game rules. No fresh dependency advisory audit or independent security review is claimed for this preview.
