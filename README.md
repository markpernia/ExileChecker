# ExileChecker

[![Download latest Windows x64 ZIP](https://img.shields.io/badge/Download-Windows%20x64%20ZIP-237a46?style=for-the-badge)](https://github.com/markpernia/ExileChecker/releases/download/v1.3.0/ExileChecker-1.3.0-windows-x64.zip)

[Release notes and SHA-256 checksums](https://github.com/markpernia/ExileChecker/releases)

ExileChecker adds two overlays to Path of Exile 2. **Rune Assistant** compares Runeshape rewards beside each row. **Item Inspector** checks a copied item and helps you find comparable listings without leaving the game.

**Windows x64 · Stable release · English item text**

## In-game preview

**Rune Assistant** ranks the rewards beside each row. Here, two Gemcutter’s Prisms are the highest-value choice at 7.27 Exalted.

[![Six Runeshape combinations with stack prices and the top reward marked BEST](docs/previews/rune-assistant.png)](docs/previews/rune-assistant.png)

**Item Inspector** shows seller prices while your inventory stays open. Click either screenshot to see the full-size view.

| Compare instant buyout prices | Choose modifiers and minimum rolls |
| :---: | :---: |
| [![Ten listings for a rare helmet with three filters active](docs/previews/seller-prices.png)](docs/previews/seller-prices.png) | [![The same helmet with the modifier editor open over the game](docs/previews/modifier-filters.png)](docs/previews/modifier-filters.png) |

## Get started

1. Extract the entire ZIP into a folder you own. Keep the `icons` folder next to `ExileChecker.exe`.
2. Run `ExileChecker.exe` as a normal user. Right-click the diamond in the Windows system tray for settings. Check the hidden icons if you don't see it.
3. Start Path of Exile 2 in windowed or borderless mode. Keep the game focused when using shortcuts.
4. For prices, choose **Market prices → Online · poe.ninja** and select your character's league. Pricing, Item Inspector and Live asks start off.

If you're upgrading, disable launch at sign-in and exit the old app from the tray first. Extract the ZIP into a fresh folder and enable launch at sign-in again if you use it.

**Switching from RuneRunner?** ExileChecker starts with fresh settings. To keep your shortcuts, overlay position and pricing preferences, copy `settings.toml`, `display.json` and `market.json` if present from `%LOCALAPPDATA%\RuneRunner` to `%LOCALAPPDATA%\ExileChecker` while both apps are closed. Future ExileChecker upgrades keep your settings automatically.

## Controls

| In the game | Default shortcut |
| --- | --- |
| Open and scan Runeshape Combinations or refresh an open list | **Ctrl + Alt + Left Click** |
| Pin or unpin rune cards | **Ctrl + F9** with Alt released |
| Inspect the item under your pointer | **Ctrl + C** |
| Inspect with advanced modifier details | **Ctrl + Alt + C** |
| Open or cancel the filter editor | **Ctrl + Space** |
| Move the Item Inspector or filter editor | Drag the title bar with the left mouse button |
| Open the current comparison on PoE 2 Trade | **Ctrl + F7** |
| Compare the exact base without extra stat filters, when available | **Ctrl + F6** |
| Dismiss the overlay | **Esc** |

The game also receives Esc. Item shortcuts require **Item Inspector**. Trade controls appear for supported identified equipment with Online mode and an active league.

## Choose a Runeshape reward

Hold **Ctrl + Alt** and left-click the button that opens **Runeshape Combinations**. Release both keys. The cards stay beside the rows by default. Click through them to choose a reward in the game.

| Card | How to read it |
| --- | --- |
| **BEST** | Highest fresh stack value that meets your minimum. The first row wins a tie. |
| **TAKE** | Another qualifying reward or a chase target. With prices off, fixed matches show TAKE. |
| **SKIP** | Below your minimum or no useful match found. |
| **—** or **Uncertain rune** | Check the reward text before choosing. The result may be random or hard to read. |

Prices cover the **whole stack**. Five orbs worth 4 Exalted each show 20 Exalted. Automatic display switches to Divine Orbs at one Divine. A **~** marks a possible upgrade. Possible upgrades and stale prices do not compete for BEST.

With **Show conversions** enabled, look below the main price for the approximate value of the same stack in your secondary currencies. The age beside the price tells you how recent it is. Stale prices and possible upgrades show only the main currency.

- A **star** marks a reward you selected under **Chase targets**. You can target specific stack sizes.
- A **gold edge** highlights high-value rewards, starting at 100 Exalted. A **↓** marks a reward below your minimum. Adjust both thresholds in **Market prices**.
- A shared icon can represent multiple rewards. Check the names when two rewards share a rune combination. **N/A** means no quote is available.

Closing the list, moving with W/A/S/D, scrolling or switching windows dismisses the cards. After scrolling, repeat the shortcut once the rows settle. Choose **Hide on Ctrl release** for hold-to-show behavior. Pinning keeps cards visible after you release Ctrl.

## Currency preferences

Open **Market prices** from the tray or Settings. Your choices are saved automatically.

- **Display currency** sets the main price to Automatic, Exalted, Chaos or Divine. Reward thresholds stay in Exalted.
- **Show conversions** controls the extra currency values for rune rewards, item estimates, seller asks and summaries. Turning it off keeps your secondary choice.
- **Secondary currency** lets you choose Automatic, a different currency or **Both other currencies**. For example, choose Exalted and Both to see the estimate in Exalted with Chaos and Divine equivalents.

If a Chaos rate is missing, ExileChecker uses the available Exalted and Divine rates. Your Chaos preference takes effect again when the rate returns. Stale estimates show only the main price. Seller listings keep the seller’s original asking currency.

## Check an item

Drag the title bar of an item card or its filter editor to move both. ExileChecker remembers the position when you release the mouse. The card stays inside the game window and shifts to fit a taller editor. Choose **Settings → Overlay → Reset Item Inspector position** to restore bottom center. Rune reward cards stay beside their rows.

Enable **Item Inspector** from the tray. Hover an item in your inventory or stash and press **Ctrl + C**. For equipment, use **Ctrl + Alt + C** to include any available affix names, tiers and roll ranges. The card appears above the bottom HUD.

| Item | What you'll see |
| --- | --- |
| Stackable item | Unit price and stack total in your display currency. Totals use the unrounded price. |
| Identified unique | An estimate for the matching name, base and corruption state when available. **Uncorrupted reference** is a comparison for a corrupted item. Precursor tablets use base and rarity. |
| Identified rare equipment | Filters for finding similar items on PoE 2 Trade. |

**Trend** shows recent price changes. **Pair** identifies the most traded exchange pair. **STALE** marks an older estimate. Item icons can represent an equipment type. Some currency tiers share an icon with II or III in the corner.

### Compare seller prices

Enable **Live asks** from the tray to see up to ten individual listings on a supported equipment check. **Instant buyout** is the default. Choose **All available** in the editor to include other listings.

Each row keeps the seller’s original price. **Equivalent** shows an approximate value in your display currency when it differs. **Automatic** uses Divine if the sample median is at least one Divine and Exalted otherwise. The rate line shows the exchange rates and when they were updated.

**Lowest ask** and **Median** summarize the visible rows only, with at least two listings. Mixed prices require fresh rates for every row. If a rate is missing or stale, you can still compare asks listed in a single currency. The market estimate is separate from the seller sample.

The match count can exceed the number of rows shown. Several listings may belong to one seller. Times show when listings were indexed in UTC. **Cached** means a recent result was reused for up to 60 seconds. Asking prices can differ from completed sales.

Click **Trade** to open the current comparison in your browser. **Base only** keeps the exact base, rarity, corruption, listing mode and unique name when applicable, but removes stat filters. A filtered rare wand search spans the Wand category, so switching to the exact base can also exclude other wand types.

### Edit filters

Click **Edit filters** or press **Ctrl + Space**. The number beside the button counts all rows, including view-only entries. Use **‹** and **›** for more pages.

| Badge | Meaning |
| --- | --- |
| **Prefix** or **Suffix** | Affix type supplied by the advanced copy. A tier appears when the game provides one. |
| **Explicit** or **Unique explicit** | An item effect without a prefix or suffix label. Unique effects often show a roll range instead of a tier. |
| **Implicit** or **Augment** | An inherent modifier or a socketed bonus. |
| **Property** or **Granted skill** | A property such as weapon DPS, defence or socket count, or a skill the item grants. |
| **Pseudo** | Total life, mana or an individual resistance across supported rolls. A combined total has no single tier. |
| **View only** | A copied line that cannot be matched to a separate trade filter. It stays out of the search. |

Unique items start with no modifiers selected. Rare wands start with up to four filters at 90%. Other rares start with up to three at 80%. Pseudo totals start unchecked.

1. Click a modifier to toggle it. To compare only a total, select its **Pseudo** row and clear the individual rolls. For example, 18% Chaos Resistance plus a 12% augment gives a 30% total.
2. Choose **80%**, **90%** or **100%** for minimum rolls. Higher rolls still qualify. Skill levels and socket counts keep their full values unless adjusted manually.
3. Click **−** or **+** to adjust one minimum. Hold **Shift** for ten steps. Added damage ranges use their average. A **Fixed** effect uses a checkbox with no numeric minimum.
4. Click **Search listings** to update Live asks, or **Open filtered trade search** to use the official site when Live asks is off. A cooldown leaves your draft open.

**Reset** restores the starting filters and Instant buyout. **Cancel** returns to the previous result. **Close** dismisses the card. Copying another item starts a new comparison.

## Preferences and troubleshooting

Right-click the tray diamond to pause **Rune Assistant** or **Item Inspector** independently. Turn both off to stop game shortcuts. **Settings → Overlay** controls size, opacity, placement and names-only mode. **Settings → Hotkeys** offers **Ctrl + F8** and **Ctrl + Middle Click** as alternative rune shortcuts. English and Spanish prompts are available. Item and rune names stay in English.

**Recommendations → Detailed planner** helps you choose recipes to keep, chase or spread. Danger ratings cannot account for your character. **Market prices → Cached only** uses saved prices offline. **Off** hides prices and disables market ranking.

| Problem | Try this |
| --- | --- |
| No cards appear | Check the tray status and focus the game. Repeat the shortcut with the list fully open. |
| No Runeshape list found on the first click | Increase **Settings → Hotkeys → Opening delay** to 600 ms. |
| A row is uncertain | Move anything covering the reward text and refresh. Check that English text recognition is available in Windows. |
| No fresh item found | Hover the item in the focused game and copy it again. Make sure Item Inspector is enabled. |
| Missing tiers | Try **Ctrl + Alt + C**. Unique effects, equipment properties and combined totals may have no tier. |
| Prices are missing or differ from another search | Check league, listing mode, corruption, base, sockets and selected minimums. A first lookup can take a few seconds. |
| Missing icons | Extract the whole ZIP again and restart ExileChecker. |
| A second launch does nothing | Use the existing tray diamond. Only one instance runs at a time. |

## Check for updates

Right-click the tray diamond and open **Updates**. Choose **Check now**, then reopen the menu to see the result. **Stable** checks for stable releases only. **Preview** includes both stable releases and prereleases. Stable builds default to Stable. Preview builds default to Preview.

Click an update notification or choose **Updates → View release notes** to compare versions and read what's changed. Notifications wait until Path of Exile 2 is minimized or closed. Windows notification settings can also silence them.

- **Remind me in 4 hours** postpones the alert. If ExileChecker is closed when the reminder is due, it checks again on your next launch.
- **Skip this version** silences that release. Choose **Updates → Undo skip for this version** to restore the alert.
- Turn off **Notify me about updates** to keep checking without interruptions.

**Check automatically** is on by default. ExileChecker checks GitHub for public release information at startup if a check is due and every 24 hours while running. This works independently of market pricing. Turn it off to use manual checks only. No item or account data is sent to GitHub.

**Download** appears in the release notes when a newer signed Windows package is available. You can cancel the download or close the window to stop it.

Choose **Install and restart** when you're ready. Confirm to restart ExileChecker. Path of Exile 2 stays open and your settings are kept. You can also close the window and return to **Updates → View release notes** later.

Keep the full extracted folder together in a location you can write to. If the new version fails to start, ExileChecker tries to restore the previous version. If recovery fails, keep the `.ExileChecker-update` folder for its backup.

## Privacy and removal

Rune Assistant checks the game window when you request a scan. If the list is still opening, it can retry up to three times. Clicking while cards are active or toggling the pin can also check the list. ExileChecker does not save screenshots.

Item Inspector reads a fresh copy while the game is focused. It rejects copies owned by another app. If Windows reports no owner, ExileChecker checks for English item text but cannot verify the source. It leaves the game copy on your clipboard and does not log or upload the full text.

Online estimates contact poe.ninja. **Live asks** sends your league, item base or category, rarity, corruption state, unique name when applicable and selected filters to PoE Trade. Browser searches include those details in the link and may appear in browser history. ExileChecker does not ask for game credentials or use account cookies. Sign in only on the official site if prompted.

ExileChecker is independent of Grinding Gear Games. The updater verifies signed downloads. Windows may still show an unknown publisher warning. Live asks uses an undocumented trade service. GGG approval has not been established. Review the [third-party tool rules](https://www.pathofexile.com/developer/docs#thirdparty) before use. Confirm valuable rewards in the game.

To uninstall, disable launch at sign-in, choose **Exit** from the tray and delete the extracted folder. To remove preferences, saved prices and optional diagnostics too, delete `%LOCALAPPDATA%\ExileChecker`.

Recipe data and rune ratings come from [PathOfExpedition2](https://github.com/iulicafarafrica/PathOfExpedition2). English trade mappings come from [Exiled Exchange 2](https://github.com/Kvan7/Exiled-Exchange-2). See the [recipe license](REFERENCE-LICENSE.txt) and [trade mapping license](EE2-LICENSE.txt).
