# RuneRunner

RuneRunner helps you choose a reward from **Runeshape Combinations** in Path of Exile 2. Open the list with **Ctrl + Alt + Left Click** to see a recommendation beside each row. You can compare stack values, mark rewards you want to chase, and click through the cards to make your choice in the game.

## Your first run

1. Extract the entire Windows x64 ZIP into a folder you own. Keep the included `icons` folder next to **RuneRunner.exe**. Start the app as a normal user and look for the diamond in the Windows system tray.
2. Run Path of Exile 2 in windowed or borderless mode. English reward names give the best results.
3. Hold **Ctrl + Alt** and left-click the button that opens **Runeshape Combinations**. Release both keys. The cards stay visible by default.
4. Choose a rune in the game. Closing the list, moving with **W/A/S/D**, or switching windows dismisses the cards. Press **Esc** to clear them manually. The game also receives Esc.

**Want prices?** Right-click the tray diamond, open **Market prices**, choose **Online · poe.ninja**, and check that the selected league matches your character. Pricing starts off. You can still use recommendations and chase targets offline.

## Inspect a copied item (development preview)

Right-click the tray diamond and enable **Item Inspector · read copied item on Ctrl+C**. It starts off. Hover an English item in your inventory or stash and press **Ctrl + C**. A translucent card appears above the HUD at the bottom center. Adjust its size and opacity in the overlay settings. Equipment icons represent the item type. Press **Esc** to dismiss the card.

- **Stackable items** show the price per item and the whole stack in Exalted and Divine Orbs. Totals use the unrounded price.
- **Identified uniques** show an estimate for the matching name, base and corruption state. If a corrupted unique has no matching listing, **Uncorrupted reference** shows what the same base typically costs without corruption. Your item's rolls and corruption can change its value. Precursor tablets use a reference price for the base and rarity.
- **Identified rare equipment** shows comparison filters. Use the trade shortcuts below to check asking prices.
- **Trend** shows recent change for the listed item. **Pair** refers to the most traded exchange pair. Listing counts and changes appear when available. **STALE** marks an older estimate.

Choose **Market prices → Online · poe.ninja** and confirm your league to load prices as you check items. A first lookup can take a few seconds. **Cached only** uses saved prices offline. Missing or ambiguous prices are left blank or marked unavailable.

RuneRunner waits briefly for a fresh copy while PoE 2 is focused and reads text at most once per shortcut. It rejects copies owned by another app. If Windows reports no owner, RuneRunner can still check newly copied text for the English item format. It cannot verify the source in that case. RuneRunner does not write to the clipboard, log the text, or send it online. The game's copy stays on the Windows clipboard. You can turn the feature off under **Settings → Privacy**.

### Live seller asks (optional preview)

With Item Inspector and Online mode enabled, right-click the tray diamond and turn on **Live asks**. Hover an identified rare or unique and press **Ctrl + C**. The banner shows up to ten individual asking prices in the sellers' currencies. The date and time show when the listing was indexed, in UTC. Prices can change, and several listings can belong to the same seller. A separate uncorrupted reference may still appear for corrupted items.

**Lowest ask** and **Median** summarize only the displayed listings. They appear when at least two listings use the same currency and no other currencies appear. The match count includes results beyond the sample. **Cached** indicates a recent search.

Live asks starts off. Enabling it sends the league, base, rarity, corruption state, unique name when applicable and selected filters to PoE Trade on supported equipment copies. RuneRunner does not use account cookies. It reuses matching results for up to 60 seconds and waits between searches. If access is denied, use the browser shortcut below. This preview uses an undocumented trade service. GGG approval has not been established. Review [GGG’s developer policy](https://www.pathofexile.com/developer/docs) before enabling it.

### Compare equipment on PoE 2 Trade

Click **Edit filters** or press **Ctrl + Space** to edit the search. You can also click **Trade**, **Base only** or **Close** when shown. The card stays open while you edit.

- **Instant buyout** is the default for every search. Choose **All available** to include other listings. **Reset** restores Instant buyout.
- Click a supported modifier to include or remove it. Select **80%**, **90%** or **100%** to set minimum rolls. A 100% minimum still allows higher rolls. Skill levels and socket counts keep the full roll unless adjusted manually.
- Use **−** and **+** to adjust the minimum. Hold **Shift** for ten steps. Damage ranges use their average. Fixed modifiers have a checkbox only.
- **Search listings** refreshes the card when Live asks is on. Otherwise, **Open filtered trade search** opens the official site. If a cooldown appears, your draft stays open.
- **Reset** restores initial filters. **Cancel** or **Ctrl + Space** returns to the previous result. **Esc** closes the card. Copying another item starts a fresh comparison.

For more detail, hover the item and press **Ctrl + Alt + C**, then open **Edit filters**. Prefix, suffix and tier badges appear when the copied text includes them. **Explicit** means the copy did not specify a prefix or suffix. **Augment** marks socketed bonuses.

**Pseudo** filters let you search for total life, mana or individual resistances across supported rolls. A total from several modifiers has no single tier. Pseudo filters start unchecked. Uncheck the individual rolls if you only want to match the total.

**Edit filters** shows the total row count. Use **‹** and **›** to browse the full list. **View only** marks copied modifiers that RuneRunner cannot match to a separate trade filter. These rows stay visible and do not affect the results.

Unique items start with no modifier filters selected. Rare wands start with up to four filters at 90% across wand bases. Other rares start with up to three filters at 80%. When comparing another tool's results, check the listing mode, league, base, corruption, sockets and each minimum.

With Online mode and an active league selected, press **Ctrl + C** on a supported rare or unique. While its banner is visible, press **Ctrl + F7** to open matching listings in your default browser, cheapest first. The search keeps rarity and corruption state. Filtered rare wands use the Wand category. Other searches keep the same base. For uniques it also matches the name.

For a wider comparison press **Ctrl + F6** when shown. It omits the extra filters while retaining the listing mode, item identity and corruption state. Asking prices can differ from actual sale prices.

Only the trade shortcut opens your browser. The league, equipment base, unique name when applicable, rarity, corruption and selected filters travel in the link and may appear in browser history. Sign in on the official site if prompted.

## Reading the cards

| Card | What it means |
| --- | --- |
| **BEST** | The highest fresh stack value that meets your minimum. The first row wins a tie. |
| **TAKE** | Another qualifying reward or a personal target. With prices off, fixed matches show TAKE. |
| **SKIP** | Below your minimum or no useful match found. |
| **—** or **Uncertain rune** | Check the game text before choosing. The reward may be random, ambiguous, or hard to read. |

The price includes the **whole stack**. For example, if one orb is worth 4 Exalted, a stack of five shows 20 Exalted. Automatic currency display switches to Divine Orbs at one Divine. A **~** marks a possible upgrade, which does not compete for BEST.

A **gold edge** highlights valuable rewards, starting at 100 Exalted. A **↓** marks a reward below your minimum. Adjust both thresholds in **Market prices**. Stale estimates are marked and excluded from ranking. **N/A** means no quote is available. Prices are estimates and may differ from actual trades.

A **star** marks a chase target. Use **Chase targets** in the tray to choose rewards, including specific stack sizes. If two rewards share a rune combination, check the names on the card. A shared icon can represent either item.

## Controls

| Action | Default control |
| --- | --- |
| Open and scan, or refresh an open list | **Ctrl + Alt + Left Click** |
| Pin or unpin visible cards | **Ctrl + F9** with Alt released |
| Clear the cards | **Esc** |
| Change preferences or exit | Right-click the tray diamond |

Scrolling clears the cards. Repeat the shortcut when the rows settle. If you prefer a keyboard shortcut, choose **Ctrl + F8** in **Settings → Hotkeys** and press it with the list open. **Ctrl + Middle Click** is also available.

## Make it yours

Use **Enable Rune Assistant** in the tray menu or **Settings → General** to pause or resume scanning. Turning it off closes the cards. The Item Inspector works independently. Turn both off to stop game shortcut handling. Your shortcuts, chase targets, and display preferences are preserved.

- **Overlay** adjusts card size, opacity, placement, and names-only mode. Choose **Hide on Ctrl release** in the tray for hold-to-show behavior. Pinning keeps cards visible after you release Ctrl.
- **Recommendations → Detailed planner** shows which recipes to keep, chase, or spread. Danger ratings are general guidance and cannot account for your character.
- **Market prices → Cached only** uses previously saved prices offline. **Off** hides prices and disables market ranking.
- **General** offers English or Spanish prompts. Item and rune names stay in English.
- **Item icons** come with RuneRunner. The ZIP includes 188 images. Some currency tiers share a base icon with II or III in the corner. If icons are missing, extract the full ZIP again and restart RuneRunner.

## Troubleshooting

| Problem | Try this |
| --- | --- |
| No cards appear | Check the tray status, focus the game, and repeat the shortcut with the list fully open. |
| “No Runeshape list found” on the first click | Increase **Settings → Hotkeys → Opening delay** to 600 ms. |
| A row is uncertain or shows two possible rewards | Move anything covering the reward text, then refresh. Check that English text recognition is available in Windows. |
| Prices are missing | Check your league and connection mode. Random or unresolved rewards may have no price. |
| A second launch does nothing | Open the existing diamond icon in the tray. Check hidden tray icons too. |

## Privacy and removal

RuneRunner reads the game window when you request a scan. Clicking while cards are active or toggling the pin can also check the list. Screenshots are not saved. Online pricing is optional and contacts poe.ninja. You never need to enter game credentials.

To uninstall, disable launch at sign-in if enabled, choose **Exit** from the tray, and delete the extracted folder. To also remove preferences, saved prices, and any diagnostic log, delete `%LOCALAPPDATA%\RuneRunner`.

RuneRunner is an independent, unsigned tool. Grinding Gear Games has not endorsed it. Review the [third-party tool rules](https://www.pathofexile.com/developer/docs#thirdparty) before use. Recognition can be wrong, so confirm valuable rewards in the game.

Recipe data and rune ratings come from [PathOfExpedition2](https://github.com/iulicafarafrica/PathOfExpedition2). See the [reference license](REFERENCE-LICENSE.txt).
