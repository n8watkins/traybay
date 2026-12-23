# Traybay's native window and widget kit

The native window began as an exact copy of the old 0.6.x app's web view window (its `app/ui` folder, removed by D71), with the changes the owner approved on 2026-11-25 and 26.
Since D63 it has the look Traybay shares with Pulse: a plain window, soft cards, pills, and details that open in place as cards under what opened them, in a window that keeps one height.
Where a spec below says "today's", it means the words and figures of the web view window, which the native window still uses unless D63 changed them.
This folder holds the shell (one window and its navigation), the shared look (theme tokens and widgets), one stub per view, and the gallery that shows them all.
Build views from these pieces only.

## See the kit

- `cargo run --manifest-path native/Cargo.toml -- --gallery` opens the gallery in a window (debug builds only; it needs no `TRAYBAY_HOME`).
- Its "Theme" links switch light, dark and High Contrast; `TRAYBAY_THEME=light|dark|contrast` picks the first one.
- `traybay-native --gallery-png <folder> [--scale 2]` writes every family, every view's shots and the whole gallery, in each theme, as PNG files, with the software renderer and no window.
- `cargo test` compares each family with `native/tests/goldens/<family>/<theme>.png` and each view's shots with `native/tests/goldens/view-<name>/<state>-<theme>.png`.
  Refresh one folder with `TRAYBAY_UPDATE_GOLDENS=view-hub cargo test`, all of them with `TRAYBAY_UPDATE_GOLDENS=1`, and look at the new pictures before committing them.
- Release builds compile `ui/main.slint` alone; debug and test builds compile `ui/debug.slint`, which adds the gallery (`build.rs`).
  So the tests need debug assertions: `cargo test --release` stops with a compile error that says so.

## Ownership: who edits what

Six view lanes run in parallel.
Each edits only the files in its row; everything else is the kit, which the shell lane owns.

| Lane | Its files |
|---|---|
| Hub | `ui/views/hub.slint`, `ui/views/hub-model.slint`, `src/view/hub.rs`, `tests/goldens/view-hub/` |
| Pinned apps | `ui/views/all-apps.slint`, `ui/views/all-apps-model.slint`, `src/view/all_apps.rs`, `tests/goldens/view-all-apps/` |
| App panel | `ui/views/panel.slint`, `ui/views/panel-model.slint`, `src/view/panel.rs`, `tests/goldens/view-panel/` |
| The status layer | `ui/views/details-model.slint` (drawn in `ui/views/hub.slint`), `src/view/details.rs`, `tests/goldens/view-details/` |
| Settings and About | `ui/views/settings.slint`, `ui/views/settings-model.slint`, `ui/views/about.slint`, `ui/views/about-model.slint`, `src/view/settings.rs`, `src/view/about.rs`, `tests/goldens/view-settings/`, `tests/goldens/view-about/` |
| History | `ui/views/history.slint`, `ui/views/history-model.slint`, `src/view/history.rs`, `tests/goldens/view-history/` |
| Shell and kit | everything else under `native/`, except `native/fixtures/` (read only) |

Every view is already wired in: its files are in `main.slint`, `shell.slint` and the gallery; its model global and module are declared; the router fills it, the window wires it, and the golden test renders its shots.
A view lane adds nothing to a shared file.

### A view's files

- `views/<name>-model.slint` holds what Rust fills: one global `<Name>Model`, and every struct and enum it uses.
  It holds no component.
  Every type it exports starts with the view's name in PascalCase (`HubLine`, `AllAppsGroup`, `PanelOpen`), so two lanes never export the same name through the chain: Slint only warns about a duplicate, and Rust then sees one of them (`view::router`'s tests check the prefix).
- `views/<name>.slint` holds one component: `<Name>View` for a page (its title bar, its `ScrollArea`, and for the hub its bottom bar), or `<Name>Card` for a view that opens in place (the app panel, Details, History: the card's content, which the hub and All apps put in a `CardFrame`), and any components only it uses.
- `src/view/<name>.rs` has `fill(ui: &dyn Models, ctx: &mut Ctx)`, called with the latest snapshot whenever the view shows or the snapshot changes, and `wire(ui: &dyn Models)`, called once per window to connect the global's callbacks.
  A callback asks for things through `view::intent` (below) and for other views through `Nav`.
  `ctx.arrived` is true on the first fill after the view began to show (opened, gone to, come back to by Back, or a new window), where today's view mounts: read a history then, or forget a "Copied" from an earlier visit; it is false on the refills of later snapshots.
  `ctx.warnings` are the recent warnings, newest first.
- `SHOTS` in the same module lists the view's golden pictures (`router::Shot`: a state name, a fixture, an app id, Compact or not, the height limit, and an optional `stage`).
  Add a state by adding a line; the golden test renders each in the shell's window, in light, dark and High Contrast.
  A state no fixture has comes from `stage`, a function in your module that changes the shot's copy of the snapshot, adds recent warnings or arms an action (`router::Stage`) before the fill; the fixtures stay as they are.
  A state that only the window holds (the problems layer open, a card's More unfolded) is set by the stage's `after`, which runs on the models after the fill.
  A shot of a card shows the window as it is once the card has scrolled into view; a shot whose height is over 600 (`WHOLE`) shows the whole page at its natural height, for reading every part in one picture.
  Times in the pictures show as the owner's window shows them, Pacific Standard Time (a fixed UTC-8) on an American 12-hour clock ("08:01 AM"), so they match on every PC and runner and line up with today's window rendered there; the window itself uses the PC's time zone and the user's clock setting (`format::since`).
- Its tests go in its module; helpers only one view needs go in its module too, not in `format.rs`.

### Your types reach Rust

`main.slint` exports `views/hub-model.slint` whole (`export * from`), and each model file exports the next one whole: hub, all-apps, panel, details, settings, about, history.
Slint allows one `export *` per file, so this chain is how a struct you declare in your model file becomes a plain `crate::ui::<Name>` in Rust.
Keep the line `export * from "<next>-model.slint";` at the top of your model file as it is (History's has none); `view::router`'s tests check the chain.
A struct declared in a view file instead of the model file reaches Rust only as a deprecated alias, which `-D warnings` refuses.
The hub stub's `HubLine` shows the pattern, and `view::hub`'s test uses it.

### Ask, do not add

Ask the shell lane for anything in the kit:

- a new widget, a new state of a widget, a new token or glyph;
- a change to a widget's look or behaviour, or to `format.rs`, `rows.rs`, `action.rs`, `confirm.rs`, `list.rs`, `icons.rs`, `intent.rs` or `theme.rs`;
- a new global the views share, a new field in a shared struct (`RowData`, `BarAction`, `TableRow` and the others);
- navigation: a new view, Back or Escape behaving differently, the window's size or placement;
- something a view needs from the host, the OS or the clipboard that `view::intent` does not offer.

### Definition of done for a view lane

- The view matches its spec below in light, dark and High Contrast.
- Its `SHOTS` cover its states (at least Normal and Compact, and each state its spec names); its golden images are refreshed and looked at.
- `npm run check:native` passes on Linux and Windows.
- Every control takes the keyboard focus, shows the ring and has its role, label and state; rows move with the arrow keys.
- Its module has a test calling `view::gallery::tests::tab_through` on a shot whose list scrolls.
- Lists are stable models updated in place by app id (`view::list::sync`); actions go through `Intent::Action`, which arms those that ask to confirm (`view::confirm`); after a sync that moved rows, `view::rows::refocus(focus, focused, model)` puts the focus back by id, in the same turn, and asks nothing for an app that left the list (a request no row takes expires after 250 ms).
- `view::a11y` checks every shot of every view without a line from the lane: a title, a name for every control and group, a state for every switch, decorative pictures hidden, and Tab stops equal to the enabled buttons and switches the tree lists.
  Give a new control `accessible-role`, `accessible-label` and, if it has one, `accessible-checked`; a picture that only decorates gets `accessible-role: none`; a text that changes without focus (a result like "Copied") goes in a polite live region.
  On Windows the same module also shows 16 states of the views in the real window (off screen, never activated) and reads its UI Automation tree as Narrator does: the view's title, every enabled button by name and focusable, every switch by name with the same on/off state as Slint, the "Copied" announcement, and Settings with its toggles all on and all off.
- No shared file changed.

## What a view may ask for: `view::intent`

Views pass only ids and keys, never a path, a URL or a command line.
The shell turns them into a host command, or into a target the snapshot or Traybay's own folders name, with the checks of `commands.rs`, and refuses anything else.
Every function here may be called straight from a Slint callback: the work runs on the shell's next turn.
A reply comes back on the UI thread to a closure that gets the window's models (`&dyn Models`); it fills the view's model and calls nothing on the shell.

| Kind | Call | Example |
|---|---|---|
| A setting, Traybay's or an app's | `send(Intent::Setting { key, on, app })` | `Intent::Setting { key: "pinned".into(), on: false, app: Some(id) }`; keys: `notifications`, `updateNotifications`, `betaUpdates`, `compact` (no app), and `launchAtSignIn` (the host writes the sign-in entry from it, D47); `enabled`, `autoStart`, `hosted`, `pinned` (an app) |
| The Updates choice | `send(Intent::UpdateMode(name))` | `Intent::UpdateMode("ask".into())`; `auto` (Install automatically), `ask` or `off` (D72) |
| The window height | `send(Intent::WindowHeight(name))` | `Intent::WindowHeight("medium".into())`; `short`, `medium` or `tall` |
| An app's memory warning | `send(Intent::MemoryWarning { app, mb })` | `Intent::MemoryWarning { app: id, mb: Some(1024) }`, in MiB, or `mb: None` to turn it off (D38); refused for an app the snapshot does not have and outside 16 MB to 1 TB (`settings::MEMORY_WARNING_MB`) |
| A host command | `send(Intent::HostCommand(name))` | `Intent::HostCommand("checkUpdates".into())`; or `reloadSettings` |
| An app's action | `send(Intent::Action { app, action, component })` | `Intent::Action { app: id, action: "stop".into(), component: None }`; armed by the first press when it asks to confirm, shown armed on the next fill (`ctx.confirms`). A row's button carries both ids: `RowData.action-id` (set by `rows::row_data`) comes back in `RowList.act(id, action)`, so a view keeps no map of its own |
| One of Traybay's targets | `send(Intent::OpenHost(target))` | `Intent::OpenHost(HostTarget::Log)`; `Log`, `Folder`, `SettingsFile`, `ReleasePage` (`HostTarget::from_name("log")`) |
| An app's item | `send(Intent::OpenItem { app, kind, key })` | `Intent::OpenItem { app: id, kind: "open".into(), key: "logs".into() }`; `kind` `open` (by key) or `menu` (by index) |
| Install an update, or try again | `send(Intent::InstallUpdate)` | downloads, verifies and installs it in place (`Shell::install_update`, D44, D47) |
| A history | `history(of, range, done)` | `history(HistoryOf::App(id), Range::Day, \|ui, reply\| fill_chart(ui, reply))`; `HistoryOf::All` is every app shown in Traybay, then Traybay; read on a worker thread; compare `reply.of` and `reply.range` with what shows now |
| Recent warnings | `ctx.warnings` | `for w in ctx.warnings { .. }` in `fill`, newest first (`intent::warnings()` in the window; a shot's `stage` sets them in a picture) |
| The status text | `status_text(snapshot)` | what Copy status copies, today's `report.rs` |
| Copy status | `copy_status(done)` | `copy_status(\|ui, ok\| ui.details().set_copied(if ok { "Copied" } else { "Could not copy" }.into()))` |
| Copy any text | `copy(text, done)` | `copy(line, \|_, _\| {})` |

Navigation is `Nav.go(View, id)`, `Nav.back()` and `Nav.close()` in Slint.
`View.panel` (an app's card) and `View.details` (the status layer) open in place: going to one opens it on the page that shows (`Nav.page`, the hub or All apps), in the place of a card that was open, and `Nav.back()` closes it.
`Nav.view` is the card or, with none open, the page; `Nav.id` is the app of a panel or of one app's history.

## The views

Each view began as a copy of one of the web view window's files (its `src/views/`, gone with the old app, D71) and its helpers in `model.ts` and `format.ts` (ported in `view::format`).
"Today's" means the shipped window as it draws on 2026-11-26; where a spec says otherwise, the spec wins.
Fixtures for shots: `busy`, `healthy`, `trouble`, `watching`, `updating`, `updateFailed`, `empty`, `pinned` and `compactTall` in `native/fixtures/`.
Their app icons are relative to the spec's examples (`icons/voicedock.svg`, as today's preview reads them); `gallery::fixture` makes them absolute, so a shot shows the real icons with no stage of its own.

### Hub (copies `Hub.tsx`, the `HubHead` and `HubFoot` parts and `components/UpdateBanner.tsx`)

- Title bar: logo, "Traybay", the level pill (`PillButton`, `format::level_words(level)`), Settings, Close.
  The pill opens the status layer (`View::Details`, a view on this page): the level, one line for each thing that is wrong (`hub::issues`: an app at the attention or problem level by its name and its row's line, a manifest that could not be read, else the reason) or "Nothing is wrong.", the recent warnings (`details::warnings`, an app's id at the start of a message said by its name) and "Copy status".
  The pill counts what is wrong when there are several ("Needs attention · 2", `hub::pill_words`); Escape, the layer's Close, a click outside it or a second press on the pill closes it.
- Under it, when something is wrong and no row says so, the line with the reason only (`AlertLine`, in the level's color).
  `hub::alert_carried` is that rule: the line is left out when an app in the main view at the attention or problem level is named by the reason, or the reason is a manifest problem, which has a row of its own; the pill still opens the reason.
- Under the title bar one quiet line, which is text and opens nothing: how many apps run and their memory (`format::title_summary_label`, "3 of 4 running · 1.9 GB in all") with the last 15 minutes of every app added up at its right (`hub::summed_history`; no chart in Compact).
  Under it, as quiet too, what Traybay itself costs (`hub::own_words`, "Traybay 13 MB · 0.1% CPU"): Traybay is never a row of its own list, and its window's memory and the pressure it last sent are in About.
- The list (`ScrollArea`): the watching note (`legacyTray`) with its own "Learn more" link; the update banner (`format::update_line(update)`); then the apps, the manifest problems and the more line.
- The apps in the main view: `format::main_view_apps(apps)` (those with `inMainView`), each an `AppRow` from `rows::row_data`, Start or Stop as today, no action while watching.
  A Normal row has the app's sparkline (its memory over the last 15 minutes, `RowData.spark-line`) beside its memory figure; a Compact row and an open row have none.
  A press on a row opens the app's card under it (`PanelCard` in a `CardFrame`); the open row shows only the icon and the name, as the card's heading, and the card carries its figures, its line and its actions.
- A manifest that could not be read: a `ProblemRow` per `problems` entry, after the apps.
- The "more" line (`MoreLine`), words only, with `more.text`, only when `more` is present; it opens All apps (`Nav.go(View.all-apps, "")`).
- An empty hub says today's "No apps yet." line.
- The bottom bar: History, which opens the Resource history page, and Log.
- Bottom bar: History (opens and closes the Resource history card) and Log.
  Start at sign-in is in Settings only.
- The problems layer: the reason on a card over the list, the rest dimmed behind it (`Theme.scrim`; nothing is dimmed under High Contrast, where the card has a border).
  Escape, its Close, a click outside it or a second press on the pill closes it, and the focus is on the pill again; "Open status details" goes on to that card.
- One card at a time: opening one closes the one that showed; Escape or a second press on what opened it closes it, and the focus is on what opened it.
- Approved differences from the web view window: the more line and the main-view filter (D32); Compact rows (D35); the look, the summary line, the cards in place and the problems layer (D63).

### Pinned apps: All apps (no counterpart today; approved 2026-11-25, D32)

- Title bar: the back arrow and "All apps"; Done at the foot.
- Two groups, "In the main view" and "Not in the main view" (`GroupHeading`), from `format::all_apps_groups(apps)`: every app `pins::in_hub` keeps, by `inMainView`, in the snapshot's order; a group with no app is left out.
- Each row is an `AppRow` with its Start or Stop as in the hub, and a Pin or Unpin action (`Intent::Setting { key: "pinned", .. }`): Unpin on a pinned app, Pin on an unpinned one.
  An app pulled into the main view by trouble is in the first group with Pin.
  Pin and Unpin are always drawn, so a touch reaches them with no hover first; they show disabled while the settings file does not read (`AllAppsModel.pin-enabled`), as the switches in Settings and in an app's card do.
  In Compact the row's line goes under the name here (`RowMain.tight`): beside the name it had no room next to the action and Pin.
- A row opens the app's card under it, on this page; Done still leads to the hub.
- Hiding never changes what runs: Unpin does not stop the app.
- Shots: `pinned` at least, Normal and Compact.

### App panel (copies `Panel.tsx`, with `PanelHead`)

- A card under the app's row (`PanelCard`), on the hub or on All apps; the row above it is its heading, and it has no title bar of its own.
- From the top: the figures on a line of their own (`format::panel_figures`: "644 MB · 12% CPU", or "1.2 GB inside WSL · 3% CPU" when the app reports memory the PC does not see in its processes); what the app is doing (`format::row_line`) with its Start or Stop and Restart beside it (`ActionButton`s from `format::row_action`, `format::restart_action`); a detail or a note at the attention or problem level; the last 15 minutes as a 30 px `Chart` (`format::chart`) with no legend.
- Then "More" (`MoreRow`), closed whenever the card opens or another app's card takes its place: the chart's legend (`chart_words`) with "24 hours and 7 days", which opens this app's history card; the app's detail, GPU, description and notes; Components (`ComponentRow` with `format::component_actions`); the app's other actions, Processes (`Table`, `format::table_row_label`), Open (`OpenLinks`, `Intent::OpenItem`), the app's settings under "In Traybay" (`ToggleRow`s: `enabled`, `autoStart`, `hosted`, then Memory warning) and its version.
- Memory warning (D38, no counterpart today): a `ToggleRow` after Turned on, off by default; on, a row of toggle `SmallButton`s, 250 MB, 500 MB, 1 GB, 2 GB and 4 GB, with the app's suggestion (`suggestedWarningMb`) and the value in force added when they are not presets, and "suggested" under the suggestion.
  Turning it on takes the suggestion, else 1 GB; every change is `Intent::MemoryWarning`.
- `ctx.app` names the app; the router closes the card when the app leaves the snapshot.
- Compact opens the same card, with the same actions.

### The status layer (was `Details.tsx`)

- `View::Details` is the hub with the status layer open (see Hub); `details::fill` fills its recent warnings (`WarningList` from `ctx.warnings`) and "Copy status" (`copy_status`, then "Copied" or "Could not copy" for 2.5 s).
- What the Status details card had lives where it is looked for: the status and its reason in the pill and the layer; how many apps run and the memory in all in the hub's summary line; each app's state, memory and processor use in its row, and when it started in its card ("Running since 08:01 AM", under More); Traybay's own memory under the summary line and in About ("Right now", `details::tray_facts`, with its window and the pressure it last sent); the log and the folder in the bottom bar and in Settings.
- No whole-PC memory (D34).
- The tray's status line opens the window on this layer (`Shell::show_view`).

### Settings and About (copies `Settings.tsx`)

- Settings: "Settings", the gear drawn pressed in, Close, and Done at the foot; the Traybay group (`ToggleRow`s for `launchAtSignIn` and `notifications`, the Updates choice as three `UpdateChoice` buttons sending `Intent::UpdateMode`, `ToggleRow`s for `updateNotifications` and `betaUpdates`, and Check now with `Intent::HostCommand("checkUpdates")`), "Shown in Traybay" (`hosted` per app), and the files links (settings file, Reload, folder, log).
  Start at sign-in shows its state from `settings.launchAtSignIn` and is disabled, with today's hint for a locked entry, only when another program made the entry (`signInForeign`); since the switch the native shell owns the entry (D47).
- New, approved (D35): View, a choice of Normal (the default) or Compact (`Intent::Setting { key: "compact", .. }`; two `ViewChoice` buttons that are one Tab stop, the arrow keys move between them), and Window height, a three-way choice Short (400, the default), Medium (500) and Tall (600) (`Intent::WindowHeight`).
  The shell applies both from the snapshot on every fill and reveal (`Theme.compact`, `Theme.height-limit`) and sizes the window; the view only draws them from `settings.compact` and `settings.windowHeight`.
  Window height is the window's height, not a limit: the window is that tall on every page and with any card open, and 85% of it with Compact rows (D63).
- Settings and About are pages with Done; the window does not change height when either opens.
- About: the back arrow and "About Traybay", Done at the foot (both return to where About was opened from), the logo beside the version, and "Right now" (what Traybay costs and the pressure it last sent, `about::facts`); today's version line (`Traybay <version>`, the end of `Settings.tsx`) on a view of its own, with the release page (`Intent::OpenHost(HostTarget::ReleasePage)`) when an update names one.

### History (copies `History.tsx`)

- A page (`HistoryView`, with `HistoryCard` inside): History in the bottom bar opens it, and "24 hours and 7 days" in an app's card opens it for that app; the back arrow beside its title, Done or Escape leaves it.
- The range buttons "24 hours" and "7 days" (toggle `SmallButton`s in a `SegmentTrack`), then one section per app: `HistoryOf::All` (every app shown in Traybay, then Traybay), or one app when `ctx.app` names it (from the app's card, with "History of every app" to widen it).
- Each section: the app's icon and name (`SectionHeading` `plain`), then "Reading" until the reply, the `Chart` and its legend, or "Nothing recorded in the last 24 hours." / "7 days."
- Read with `intent::history` when the view arrives (`ctx.arrived`, as `History.tsx` reads on mount) and when the range changes, not on every fill; drop a reply whose `of` or `range` is not what shows.
  The reply always comes, with no items when there is nothing to read.

## The product's name

The window says the product's name from one constant, `view::PRODUCT` in Rust, which `router::wire` copies to `Product.name` for Slint on every window (the gallery's `fill` too).
The owner decided to rename the product Traybay at the native switch: for the window that is the one line of `PRODUCT`.
Use `Product.name` (Slint) or `view::PRODUCT` (Rust) wherever today's words name the product ("In Traybay", "Start with Traybay", "About Traybay"), never the literal; keep the literal where the words name the old PowerShell tray ("Your PowerShell Traybay ...").
`router::tests::the_product_name_is_one_constant` fails on a literal anywhere else in the views, the widgets and the kit's modules.
The tray menu and the logs (`tray.rs`, `shell.rs`, `main.rs`) are outside the window and not covered yet.

## Tokens

- Never write a colour, a font size or a radius in a view: use `Theme.bg`, `Theme.muted`, `Theme.text-small`, `Theme.radius-card` and the rest.
- The window applies the theme (`Theme.dark`, `Theme.contrast`, `Theme.system`, `Theme.font-family`) every time it is revealed, and Compact and the height limit on every fill and reveal; a view never sets them.
- Under High Contrast every token already maps to the system's colours as a browser does under `forced-colors`; test `Theme.contrast` in a view only where the CSS has a `forced-colors` rule for that part.
- `Theme.motion` is how long a transition takes (180 ms, 0 with `Theme.reduce-motion`, which the shell sets on every reveal from Windows' animation setting and the tests always set); a card unfolds (`CardFrame.open`), the problems layer drops and a page slides in with it, and a transition never holds a click (D63).
- `Theme.compact` is the Compact setting and `Theme.height-limit` the window-height setting (`height-short` 400, the default, `height-medium` 500, `height-tall` 600).
- Gaps: `Theme.gutter` (10 px at the sides of banners and sections), `Theme.section-gap` (6 px), `Theme.banner-gap` (8 px).
  A list has padding 2px 6px 4px; rows go straight into it.
- Single lines of text use `Label` (a CSS line box, elided); wrapping text uses `WrapLabel`.
  Both take the CSS `line-height` (`line-height: Theme.line-height-note`, 1.4 unless set), put the baseline exactly where today's window does (`Theme.css-baseline`: Chromium rounds the font's ascent and descent and floors half the leading) and add up to exact line heights.
  Never show words with a bare `Text`: Slint centres the font's own line, up to a pixel lower than Chromium, and rounds a text's height up to a whole pixel, which adds up down a view.
  Give a text in a row a least height (`min-height`), never a fixed `height`: a fixed height caps the whole row at one line.
- The font stack is "Segoe UI Variable Text", then "Segoe UI" (`view::theme::font`).
  Its digits are tabular except "1", which is narrower: figures that change are right-aligned in a column at least 50 px wide (`AppRow`, `ComponentRow`), so only their left edge can move, never what is beside them.

## Widgets

- `TitleBar`: the hub's (logo, "Traybay", the level pill as a button with `pill-opens`, Settings, Close) and a page's (`back`: the title at the left with no logo; with `back-arrow`, History, All apps and About, a back arrow before it and no Close; Settings has Close and the gear, drawn pressed in with `settings-active`, and a press on it leaves).
- Colors: every color is a `Theme` token; one accent (`Theme.accent`) is every interactive thing (switches that are on, Done and Install, links, chosen choices and segments, the focus ring), green is only a level, and charts have memory in violet and the processor in `Theme.cpu`, the muted gray (D63).
- A change of View or Window height glides the Windows window to its new height (`session::Glide`, from the shell's `place`); the web demo's canvas lands at once, as a canvas resized each frame stays blank (D63); every other change of the window is a page, a card or the layer, with `Theme.motion`.
- `DoneBar`: a page's way out, "Done" across the foot of the window, the same on Settings, About, All apps and the Resource history, as Pulse's Settings has it; Escape does the same.
- `BottomBar`: `links` as `BarLink`s.
- `AlertLine`: the one line under the title bar when something is wrong and no row says so, in its `level`'s color; only what is wrong.
- `CardFrame`: a card that opens in place, joined to the row above it; a group with the card's name for a screen reader.
  When it opens it asks the view's `ScrollArea` to show it (`Reveal`): the list scrolls the least distance that shows the card with its row, and the top of a card taller than the room.
- `MoreRow`: the row inside a card that unfolds the rest ("More", with a chevron and its expanded state).
- `RowList` (a stable `[RowData]` model, rows built by `view::rows::row_data`), `AppRow`, `ProblemRow` (a manifest that could not be read; one line in Compact), `MoreLine`.
  A Normal app row is two lines: the name, the sparkline and the memory, then what the app is doing, which runs under the sparkline to the CPU figure; a line at the attention or problem level is never cut, it wraps and the row grows; a row without an action keeps today's 26 px in Normal and a Compact button's 24 px in Compact, so Traybay's own figure lines up with the apps'.
  An `AppRow` may carry an `extra` text button after its action (All apps' Pin or Unpin): the row's third part for the arrow keys, its hover and `rows::refocus`, as wide as `extra-widest` in every row so the figures line up; it is always drawn (`all_apps::tests::pin_is_always_there_and_a_press_on_the_row_opens_its_card`).
  A row stays hovered while the mouse is on one of its buttons, as today's `.app:hover`.
  A row whose card is open (`open`) shows only its icon and name, with the card's fill and square bottom corners; `expandable` gives it the expanded state a screen reader says.
- `Pill`, `PillButton` (the pill as a button, the hub's), `Tag`, `AppIcon` (28, 24 small, 18 compact, with the level dot; an app without a readable icon gets a tile of its initials on a color from its id, one initial under 20 px, `AppMark` from `Icons::mark`; docs/DECISIONS.md, D52), `ProgressBar`.
- `IconButton`, `ActionButton` (a card's Start, Stop or Restart: a glyph and a word), `SmallButton` (plain, primary, or a toggle that looks primary when `checked`; `widest` keeps one width across its words; `segment` inside a `SegmentTrack`, the track a choice of ranges sits in), `LinkButton`, `QuietLink` (a muted link with a chevron), `TextLink`, `HeadLink`; armed buttons show `armed`, which Rust sets.
- `Banner` (`BannerKind` info, attention or problem; glyph, text, detail, progress, two buttons, a link that opens more text).
  With a `link`, pass the paragraph's `words` too (`format::words(text)`, set once, not on every fill): the words flow in 1.45 line boxes and the link follows the last one on its line, as today's inline "Learn more" (without `words` the paragraph wraps as usual and the link goes under it).
- `Section` (a labelled region), `SectionHeading` (with `has-links` for links at the right, or `plain` with an app icon for the history), `GroupHeading`, `Divider`, `Switch`, `ToggleRow`.
- `Say` with `SayLine`s, `ActionsRow`, `ComponentRow`, `OpenLinks`, `KeyValues` (values wrap), `WarningList`, `Table` (text cells and numbers wrap, headings and tags stay on one line, and the columns share the width as CSS's auto table layout does; row labels from `view::format::table_row_label`; `end: false` leaves out the 6 px of `.table-end` after the last row, for a table today's view ends without it).
  A first cell's `small` follows the name on its line while both fit, as today's inline `<small>`, and goes under the name when not; the first column's least width is the longer of the two longest words, never more than the room the other columns leave in a section (`card-width`), so the table never runs past its card (a word wider than that breaks inside).
  `Table` sizes its columns as Chromium's auto table layout does for a `width: 100%` table: a column's max-content is its widest cell on one line and its min-content its widest cell's longest word (a heading or a tag keeps its width), each with the padding.
  When the max-contents fit the table's width (`card-width`), each column takes its max-content and the spare width in proportion to it; when they do not, each takes its min-content and the room between the sums in proportion to how far its min-content is from its max-content.
  The first column's min-content never asks for more than the room the others' max-contents leave, so the table never runs past its card.
  The widths come from hidden measures (`CellMeasure`, one `ColumnMeasure` for each of the six columns a `Table` can hold, `max-columns`), which measure a text at 8 times its size, because Slint rounds a text's widths up to a whole pixel, and with `Theme.tabular` (every "1" as wide as a "0"), because today's table has tabular figures and Slint's text has none; a number wraps where its tabular figures would.
  A seventh column is a mistake `Theme.misuse` reports: a panic in debug and test builds, an error in the log in release builds.
  Rows of buttons (`ActionsRow`, a `ComponentRow`'s buttons) are a `FlexboxLayout`, which rounds every item to whole pixels (a 24.8 px button became 25, a pixel more every row); `Theme.flex-height` gives the rows their exact CSS height and `SmallButton` draws its own, so wrap such rows through those two and not with a bare `FlexboxLayout`.
- `Spark`, `Chart` and `ChartLegend`: path commands from `view::format::spark` and `chart`, words from `chart_words`.
- `ScrollArea`: the one scrolling part of a view.
- `FocusProbe`: where the focused control is, for the keyboard test only; the headless platform's clock moves only when a test calls `gallery::advance`, so a smooth scroll or a timer ends exactly when the test says.
- `TooltipLayer` is the window's; any control or `TipArea` with a `tooltip` shows it once per hover, disabled controls included.

## Behaviour the kit gives every view

- Every open by the tray icon shows the hub, as today; the tray's status line opens the hub with the status layer open.
- The window keeps one height (D63): the Window height setting (400, 500 or 600), and 85% of it with Compact rows (340, 425, 510), on every page, with any card open and with any number of apps (`Session::content_height`, `FlyoutWindow.content-height`; `router::tests::the_window_keeps_one_height_and_a_card_is_no_visit`).
  A page or a card that needs more scrolls inside it.
- A new page puts the keyboard focus at its top, where a screen reader says its title (`Nav.title`, which the router sets), and Tab goes on to its first control.
  A card is not a new page (`Nav.visit` counts pages): the focus stays on what opened it, and its group is named for a screen reader.
- A group of controls the arrow keys move within is one Tab stop: `Pressable` and `SmallButton` take `tab-stop` (default true), and the group sets it false on all but one (Settings' window height: the chosen one, the first when none is chosen).
- Keyboard: every control takes the focus from Tab and shows the ring; `AppRow` moves with Up, Down, Home, End, Left and Right as `keyboard.ts` does (`RowFocus`), and Rust can focus a row by app id (`RowFocus.to-id`), even a row a reorder just made anew.
- Focusing a control in the list scrolls it into view, by the least distance that shows it; the title bar's and bottom bar's controls never scroll the list.
  The scroll is Slint's own (a newly focused item scrolls every `Flickable` around it into view, smoothly unless Windows' animations are off); the kit adds none, so there is one scroll, never two that add up.
- An action that asks to confirm is armed by the first click for 4 seconds, held by app, action and component in Rust, so a refresh or a reordered list keeps it on its app; any view change and hiding the window disarm everything.
- An app's card (or one app's history) closes when its app leaves the snapshot, and Back forgets views of apps that are gone.
- Escape closes the problems layer, else the open card, else goes back, or in the hub hides the window; Back returns to the page before.

## Rules for every view

- Words and numbers come from Rust (`view::format`, ported from `format.ts` and `model.ts` with today's rounding), never formatted in Slint.
- Every control is in a bar (the title bar or the bottom bar, `in-bar: true`) or inside the view's `ScrollArea` (`tab_through` checks it).
  Room below a list's last row (padding, the flyout's 6 px) goes inside the `ScrollArea`, as today's, so the last row scrolls up to its own room above the bottom bar.
- Do not use whole-PC memory (`memory.freeGb`, `memory.totalGb`, `memory.level`, `memory.system`): it is gone from Traybay (D34).
- Show the real N8 icon (`view::icons::traybay()`, or `native/icons/128x128.png` in Slint) wherever the app's own icon shows.
