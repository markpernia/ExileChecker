# RuneRunner 1.2.0-dev.14.6 · Personal preview

This Windows x64 package includes Rune Assistant, Item Inspector and optional Live asks. It is unsigned and intended for personal use. See [README.md](README.md) for controls, privacy settings and removal instructions.

## What changed

- Item Inspector can compare individual seller asks and open filtered searches. Instant buyout is selected by default.
- Advanced item copies can show prefix, suffix, tier and roll range details. Optional pseudo filters combine supported life, mana and resistance rolls.
- Unique effects have a separate label. Fixed effects such as the minion attack speed modifier on Trenchtimbre can be matched without entering a number.
- Spirit increases on sceptres use their own trade filter. The preview includes 188 local item icons.

## Verification scope

The Windows x64 build passed formatting, Clippy, 87 standard tests and checks for common local build paths. Nineteen additional tests were excluded from the standard run. Tray startup, duplicate launch and graceful shutdown passed separately. Offscreen render checks used sample items. The tests do not establish coverage for all items, languages or game versions.

The ZIP includes the executable, player guide, this note, third-party notices, dependency inventory and the icon set. Keep the icons folder beside the executable. Settings, caches, test screenshots and account details are excluded. Compare the ZIP and extracted executable against the separate SHA-256 file. A checksum can detect a changed file when the reference is trusted. It does not authenticate the publisher.

## Limits and third-party services

Online estimates use poe.ninja. Live asks sends equipment search criteria to an undocumented PoE Trade service. Neither service is required for offline rune recommendations. Trade availability and rate limits may change. Approval from Grinding Gear Games has not been established. Review the [developer policy](https://www.pathofexile.com/developer/docs) before enabling online features.

Keep this build private. Before distributing any build, review artwork permissions, third-party notices, [poe.ninja contact guidance](https://poe.ninja/docs/api), dependency advisories and the current game rules. No fresh dependency advisory audit or independent security review is claimed for this preview.
