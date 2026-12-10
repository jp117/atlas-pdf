# Atlas PDF

Atlas Switch's PDF workbench for construction drawings: a fork of
[PdfCraft](https://github.com/storytold/pdfcraft), the open-source, clean-room Acrobat
reimplementation in Rust (MIT OR Apache-2.0), with tools for quoting switchgear from electrical
drawing sets.

Everything PdfCraft does still works: viewing, search, comments, forms, organizing pages,
redaction, signatures, printing, the command-line tool and the opt-in MCP server. Atlas adds the
features below. For the upstream feature list, see
[PdfCraft's README](https://github.com/storytold/pdfcraft#readme).

**To install it** on Windows, download `AtlasSwitch.AtlasPDF-win-Setup.exe` from the
[latest release](https://github.com/jp117/atlas-pdf/releases/latest) and run it. On Linux,
download `AtlasSwitch.AtlasPDF.AppImage`, make it executable and run it. Neither needs
administrator rights, and both keep themselves up to date. See
[Installing and releasing Atlas PDF](docs/releasing-atlas.md).

## What Atlas adds

### Takeoff marks

Box equipment on a drawing to record whether Atlas quotes it:

| Key | Status                   | Colour |
| --- | ------------------------ | ------ |
| `1` | Included                 | green  |
| `2` | Included w/ comments     | yellow |
| `3` | Excluded                 | red    |

- Press `1`, `2` or `3`, or click the green, yellow or red box at the bottom of the tool strip
  beside the page (also in **Menu ▸ Atlas**), and drag a box over the equipment. Boxes are
  filled with a see-through tint of their colour, so the drawing stays readable.
- The box is labelled with the text inside it, including AutoCAD SHX text, so a disconnect boxed
  on an AutoCAD sheet arrives labelled `1600A D.S.#1 1500A FU`.
- Every box goes on in one drag, yellow included: comments are written on the quote, not on the
  boxes.
- Click a box (without dragging) to select it: `Delete` removes it, and `1`/`2`/`3` re-mark
  it. With nothing selected, `1`/`2`/`3` pick the tool.
- The **Takeoff** panel (the side panel a box tool opens, or **Takeoff** on the rail at the
  right edge) lists every mark sheet by sheet with a count per status. You can filter
  it and edit a mark's status and label, and **Export takeoff as CSV** saves the list (page,
  sheet, status, label, author).

Marks are standard PDF Square annotations with the subject `Atlas Takeoff: Included` (etc.), so
Acrobat and Bluebeam show them in their markup lists. Atlas's own data lives in a private
`/AtlasTakeoff` dictionary that other programs keep. A Square markup drawn in another program
with an Atlas subject counts as a mark too. Saving appends an incremental update, so the
original drawing's bytes are never rewritten.

### AutoCAD SHX text is text, not comments

AutoCAD exports SHX-font text as vector strokes plus an invisible annotation for each string
(author `AutoCAD SHX Text`). On electrical sheets that is most of the equipment text, so Acrobat
and upstream PdfCraft list hundreds or thousands of junk "comments" while search finds none of
the equipment. Atlas keeps those annotations out of the comment list and adds their text to the
page, so search, copy and the text tools all find it.

### Layers for construction drawings

The Layers panel groups layers:
- **by trade**, from NCS layer names (`E-POWR-RISE` is Electrical, `A-WALL` Architectural), with
  a keyword fallback for non-standard names;
- **by drawing**, from xref prefixes (`ARCH-BG|A-WALL`, `1ST FLOOR BG$0$BG`).

It also:
- merges same-named layers from combined files into one row;
- has a search box, a per-group eye and **Only**;
- has **Electrical focus**, which hides the architectural, interiors, structural, civil,
  landscape, mechanical and plumbing backgrounds in one click.

`Page N` sheet containers from combined files stay on through every preset.

### Tabs in several windows

Drag a document tab down out of the tab strip and let go: it opens in a window of its own, with
its unsaved changes and undo history. Drag it past the edge of the window and the new window comes
along at once, staying under the pointer while you hold the button, onto any monitor, and stays
where you let go. Taken from a maximized window, it opens maximized on whichever monitor you drop it
on, the one it came from included; otherwise it is never bigger than the monitor it lands on. Inside the window a drag works as
before: the right half of the page splits the view. Carry it over any window's tab strip, the one it came from included, and the window steps
aside while a line marks where the tab will land; let go there and it joins that strip. Escape
puts the tab back where it was. A tab's right-click menu has **Move to new window** and
**Move to window**, and the **Window** menu can merge every window back into one.

On Wayland, which doesn't let apps place windows, the tab's window opens when you let go instead,
and a tab dropped on another window opens its own window (use **Move to window**).

This started as PdfCraft's pull request
[storytold/pdfcraft#3483](https://github.com/storytold/pdfcraft/pull/3483), which upstream closed
unmerged. Since v0.23.2 it is built on the craft framework's tab strip and window host
(`ui-egui/src/atlas/windows.rs`). Carrying the tab in its own window is
`ui-egui/src/atlas/tear_off.rs`.

### Pages between windows

Drag page thumbnails out of the Pages panel and onto another Atlas PDF window. Over its Pages
panel the pages are copied in at the gap under the pointer; over its pages, before the page under
the pointer (its upper half) or after it (its lower half). A line marks the place while the button
is held. The copies are selected and the window comes to the front. The document they came from
keeps them. Escape, or letting go anywhere else, changes nothing. One Undo in the receiving
document takes the pages out again.

The drop needs to know where each window is on screen. X11 and Windows say so; Wayland doesn't,
so there the pages stay in their own window, and Copy and **Paste after** in the thumbnails' menu
do the same job. The code is `crates/ui-egui/src/atlas/page_drop.rs`.

### Printing drawings by page size

Print reads each PDF's page size, preselects the paper and the printer that **Printer rules** give it
(Actual size for wide-format drawings), and says why. It warns before sending anything that goes
against the rules, with a one-click fix, sends mixed sizes as one job per size, and asks rather than
falling back when no rule applies. The paper stays within what the selected printer takes. `doc_print` does the same with `paper` and `printer` set to `auto`.
See [Printing drawings in Atlas PDF](docs/printing-atlas.md).

### Takeoff for agents

`pdfcraft-cli run` and the MCP server gain `takeoff_list`, `takeoff_add`, `takeoff_update` and
`takeoff_export`, so a quoting agent can read an estimator's marks or draft its own. For
example:

```sh
pdfcraft-cli run --root "C:\jobs\2500363" --script takeoff.json
# takeoff.json: [{"tool":"doc_open","args":{"path":"E-600.pdf"}},
#                {"tool":"takeoff_export","args":{"doc":1,"out":"E-600 takeoff.json"}}]
```

## Building on Windows

Requirements:
- Rust 1.95 or later (`winget install Rustlang.Rustup`);
- Visual Studio Build Tools with the C++ workload
  (`winget install Microsoft.VisualStudio.BuildTools --override "--add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"`).

```sh
cargo run -p pdfcraft -- drawing.pdf        # the desktop app (debug build)
cargo build --release -p pdfcraft -p pdfcraft-cli
cargo test -p pdfcraft-atlas                # Atlas's own rules
```

Scope builds and tests to the crates you touched (see `CLAUDE.md`). A full workspace build takes
about 11 minutes on a 12-core machine.

### Installing a local build

Everyone else installs Setup from the latest release (above). To try a build of your own:

```sh
cargo build --release -p pdfcraft -p pdfcraft-cli
cargo xtask models                      # OCR models for Scan & OCR (optional)
powershell -ExecutionPolicy Bypass -File packaging\windows\install-atlas.ps1
```

This installs Atlas PDF for the current user in `%LOCALAPPDATA%\Programs\Atlas PDF`, without
administrator rights. It adds a Start menu shortcut and an "Open with Atlas PDF" entry on PDFs,
and registers the app so it can be the PDF default. Windows leaves that choice to you: the
script opens **Settings ▸ Default apps ▸ Atlas PDF**, where you set `.pdf` to Atlas PDF. Run it
again after a new build to update (close Atlas PDF first). Add `-Uninstall` to remove it; your
settings in `%APPDATA%\AtlasPDF` are kept. A script install doesn't update itself, and it shares
its registry entries with a Setup install: keep one or the other.

To publish a release, see [Cutting a release](docs/releasing-atlas.md#cutting-a-release).

## Working on the fork

PdfCraft moves fast: hundreds of commits a day, with `crates/ui-egui` the most contested. Atlas
code is kept out of upstream files so merges stay cheap:

| Where                                     | What                                                              |
| ----------------------------------------- | ----------------------------------------------------------------- |
| `crates/atlas` (`pdfcraft-atlas`, L4)     | Layer grouping and takeoff marks: pure rules with unit tests     |
| `crates/render/src/shx.rs`                | SHX text as page text                                             |
| `crates/ui-egui/src/atlas/`               | Takeoff tool, Takeoff panel, Layers panel, Atlas menu             |
| `crates/automation/src/atlas.rs`          | `takeoff_*` tools                                                 |
| `crates/atlas/src/print_rules.rs`         | Printer rules and choosing by page size: pure rules with tests    |
| `crates/ui-egui/src/atlas/print_routing.rs`, `print_rules_ui.rs` | The Print dialog following the rules; Preferences ▸ Printer rules |
| `crates/atlas/src/printer_papers.rs`, `crates/ui-egui/src/atlas/printer_papers.rs` | Which papers a printer's driver takes, and keeping Print's paper to them |
| `crates/automation/src/atlas_print.rs`    | `doc_print`'s `auto` mode, `print_plan`, `print_rules*`           |
| `crates/ui-egui/src/atlas/windows.rs`     | Document tabs across several windows                              |
| `crates/ui-egui/src/atlas/tear_off.rs`    | A dragged-out tab carried in its own window, across monitors      |
| `crates/ui-egui/src/atlas/page_drop.rs`   | Page thumbnails dropped into another window's document            |
| `crates/ui-egui/src/atlas/updates.rs`, `platform/updates.rs` | Update check and install from Atlas PDF's releases |
| `crates/atlas/src/drawing_compare{,/overlay,/run}.rs`, `crates/ui-egui/src/atlas/drawing_compare.rs`, `crates/automation/src/atlas_compare.rs` | Atlas ▸ Compare drawing sets… and `drawing_compare`: sheets paired by sheet number, text matched by position, an overlay PDF (old red, new blue) with each change as a comment |

Upstream files carry one- to three-line hooks, each marked `Atlas fork`:
- `engine/src/{edit,edit/labels,edit/run,history,document,comments,error}.rs`: the takeoff edits
  and SHX filtering;
- `render/src/{lib,text/device,inspect/annotations}.rs` and `render/src/raster{,/pool}.rs` (the
  shared image cache);
- `ui-egui/src/{lib,state,app,canvas,chrome,commands,control,editing,home,hotbar,menus,notices,panels}.rs`;
- `ui-egui/src/app/{control,files,picks,prefs,reload,settings}.rs`, `canvas/{image_pick,page_tools}.rs`,
  `chrome/{doc_tabs,mode_bar}.rs`, `commands/catalog.rs`, `control/host.rs`,
  `dialogs/{about,preferences,rename_ui}.rs`, `editing/close.rs`,
  `panels/{layers,pages,right,side_panels}.rs`, `persist/{last_session,recovery}.rs`,
  `workflows/combine_ui/session.rs` and `workflows/print_ui{,/body,/dialog,/draft}.rs`;
- `automation/src/{lib,dispatch,tools}.rs`;
- `xtask/src/layers.rs`.

The takeoff tool is a page tool (`atlas/takeoff_tool.rs`, a `CanvasTool` run from
`canvas/page_tools.rs`), so upstream's tool host decides which tool gets a press and the cursor.
Its 1, 2, 3 and Delete keys are commands (`commands/catalog.rs`).

The Atlas menu is part of upstream's menu bar (`ui-egui/src/menus.rs`, from craft-menu), so on
macOS it is in the native menu bar too.

Search for `Atlas fork` to find them all.

Rules for Atlas code:
- **Plain English strings** in Atlas UI. Every `tl!("…")` literal must be translated in about
  16 upstream catalogues, or tests fail.
- **Hooks, not edits.** Add a call into `atlas/`, not logic in an upstream file.
- **PdfCraft's rules still apply** (`AGENTS.md`, `CLAUDE.md`): never panic, clean-room,
  attribution for every asset, and quality gates before each commit (`cargo fmt --check`,
  clippy with `-D warnings`, the tests, `cargo xtask layers`, `cargo xtask assets`).
- **Clean-room.** Never look inside Adobe Acrobat's install folder or reverse engineer it.
  Behaviour comes from ISO 32000, public documentation and the drawings themselves.

### Taking changes from upstream

Our `main` is Atlas PDF's own line of development, not a copy of PdfCraft. PdfCraft is a
fetch-only `upstream` remote that we merge from on a branch, never straight into `main`:

```sh
git remote add upstream https://github.com/storytold/pdfcraft && git remote set-url --push upstream DISABLE
git fetch upstream
git merge-tree --write-tree --name-only main upstream/main   # exit 0: merges cleanly; otherwise lists the conflicts
git switch -c chore/merge-upstream-<date> && git merge upstream/main
```

A merge that conflicts is still worth doing: PdfCraft gains hundreds of fixes a day, and a fork
that skips them only gets harder to merge. Resolve each conflict by re-applying what Atlas changed
(`git diff $(git merge-base main upstream/main) main -- <file>`) onto upstream's version, and keep:
- **Updates from Atlas PDF's releases.** `apps/pdfcraft/src/updates.rs`, `ui-egui/src/platform/updates.rs`
  and `atlas_install.rs` stay ours; upstream's craft-update installs PdfCraft's releases.
- **The brand.** No ArtCraft logo, Discord or community card; names and folders come from
  `pdfcraft_atlas::brand` (upstream code added since the last merge may hard-code "PdfCraft").
- **Atlas's image decoding and sampling patches** in `vendor/hayro*` (vendor/README.md lists them),
  renumbered after upstream's own when both add patches.
- **Image drawing that works per tile.** Upstream's `draw_image` shrinks whole images. Ours works out
  what a tile shows (`visible_window`, `sample_window`, `area_window_rgba`), decodes very large
  JPEGs at the size they are drawn (`reduced_jpeg_divisor`), and keeps decoded images with a
  least-recently-used budget. A merge that loses this makes big drawing sets slow again:
  time one (`crates/render/examples/page_timing.rs`) before and after.
- **Every `Atlas fork` hook.** `crates/atlas/tests/fork_hooks.rs` counts the marked lines in every
  file and fails when a merge drops one. When a hook moves (upstream split the file), update its
  `HOOKS` table in the merge; never lower a count without finding where the hook went.
- **Atlas's craft-pages patches.** `vendor/craft-pages` is craft-libs' `crates/pages` at the pin
  in its `Cargo.toml`, with Atlas's patches (vendor/README.md lists them). When upstream moves
  its craft-libs pin, copy the new `crates/pages` over it and re-apply them, or drop the copy once
  craft-libs has them.
- **Tabs in several windows** are Atlas's own (`ui-egui/src/atlas/windows.rs`, `tear_off.rs`,
  `page_drop.rs`); upstream PdfCraft has one window. If upstream ships its own several-window
  design, take upstream's and drop ours with its hooks.

To take one particular fix whose commit applies cleanly, use `git cherry-pick <commit>`. After
taking anything from upstream, run the quality gates on the crates it touched and
`cargo test -p pdfcraft-ui-egui -p pdfcraft-render -p pdfcraft-atlas -p pdfcraft-engine` before
pushing. The engine's `takeoff_boxes_are_see_through_when_drawn_and_after_a_save` renders a
takeoff box over a sheet, so it fails if a merge loses the `/ca` fill opacity anywhere between
the annotation and the renderer.

## Next

- Submittal review: filter returned engineer comments and stamps by reviewer and sheet, track
  approved / revise-and-resubmit, export a comment log.
- Revision compare for REV-0 / REV-1 shop drawings.
- Markup and respond: clouds, callouts and stamps on layers.
- Remember layer choices per file.
- An Atlas icon (the installer and app still use PdfCraft's).
- Code-sign the installer, so Windows stops warning on the first install.
- Hand takeoff marks to the switchgear quoting agents (`takeoff_export` JSON).

## Licence and credits

Atlas PDF is a modified version of PdfCraft, © the PdfCraft contributors, used under
MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`). Atlas's changes are under the
same licences. Every bundled asset is listed in `ATTRIBUTION.md`.

The ArtCraft name and logos are trademarks of the ArtCraft Team and are not part of this fork.
