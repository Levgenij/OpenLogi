# Upstream sync log

Newest first. One entry per merge of `origin/master` into the theme branch.

## 2026-12-02 — after the sync (no upstream merge)

PR #1904 review fixes on the theme branch, upstream base still `0cae2818`:

- `218a8bfe` docs: `action_ring.theme` in `docs/CONFIGURATION.md`, themes in `README.md`.
- `b66e9093` test: `the_preview_follows_the_theme` holds `LOCALE_LOCK`.
- `197de5ae` fix: card clicks go through `RingView::choose`, which refuses a choice once
  the exit plays (a second click or a click after a cancel changed the pressed card
  without sending its command). Test `a_closing_look_refuses_another_choice`.
- `94f0602c`, `8ee5cbeb` docs: no `fork:` markers or "fork"/"upstream" wording left in
  the PR's code; the hooks are tracked in [fork-architecture.md](fork-architecture.md).
- Branches: `.ai/` moved to the new product branch `themes`; finished and superseded
  branches turned into `archive/*` tags (see [README.md](README.md#branches)).

Follow-up status: `fix/capture-session-panic-recovery` landed upstream as #1902.
`fix/windows-debug-main-stack` is PR #2126; a tester reports `rust-i18n` 4.2.4 removes
the cause (upstream is on 4.2.1), so a bump may replace it. CI's `cargo-deny` currently
fails on a yanked `pin-project-lite` in upstream's lockfile, independent of the fork.

## 2026-12-02 — `213cd9b6` → `0cae2818` (311 upstream commits)

**Branch:** `sync/upstream-2026-12-02` off `feat/overlay-ring-skin-v2` (`c1955eb3`).

**Upstream changes that reached the ring:** direction-based slot aiming with a dead zone
(#2655, `a0cafb1a`), per-device ring size `ActionRingSize` (`75f92fd1`), release-to-select
with `Agent::action_ring_unhover` and `OverlayCommand::Hover { slot: Option<_> }` (v45,
`466b3bd4`), floating translucent slots with tailed labels and a beam (`de755247`,
`e0e55224`), right-click cancel (#2533), macOS ring-window warm-up (#2645), named overlay
windows (#2660), `gpui_component` → `gpui_kit` (#2229), GUI focus-ring / press-feedback
guards, `openlogi_ui::color::neutral` + `ui-neutral-owner` guard, `color` gated on the
`gpui` feature, protocol v43–v46.

**Conflicts (38 files) and resolutions:**

- core/agent-core/state/ipc field and setter conflicts: upstream first, `theme` after.
- `PROTOCOL_VERSION`: upstream 46 (released in `v0.9.1-beta.144`) → fork **47**, with a
  separate `/// v47:` line. Invocation golden gained the trailing theme byte
  (`2a0100034375740007010266720201`).
- 24 locale catalogs: upstream's 5 size keys, then the 7 theme keys.
- `overlay/src/ring.rs`: took upstream's file whole. The fork's old `ring/classic.rs` (a
  copy of the *previous* upstream look) was deleted — Classic is now upstream's current
  ring. All theme plumbing moved out of `ring.rs` into the new fork-only
  `ring/look.rs`; `ring.rs` keeps ~40 lines of hooks (was ~550 lines of fork diff).
- Themes adapted to release-to-select: `hover_slot()` now reports `Hover { slot: None }`
  when the pointer leaves the hovered slot (new test
  `leaving_a_themed_slot_reports_the_ring_unhovered`).
- Window sizing: upstream's `Pixels` edge replaced by the fork's `WindowEdge
  { design, shrinks }` in `RingPlacement::capture`; Classic uses `Geometry::of(size)`,
  themes their `DESIGN_EDGE` and shrink to short displays. Upstream's Windows placement
  tests restored verbatim (the fork had rewritten them to In Motion numbers); fork tests
  appended separately.
- `desktop/src/features/action_ring.rs`: took upstream's file whole; theme picker and the
  four themed previews moved to the new fork-only `action_ring/themed_preview.rs`, ported
  to `gpui_kit` and to `focus_ring(pal)`. Classic's preview is now upstream's preview; the
  theme row uses upstream's `stacked_row` + `control_select`.
- `openlogi-ui/src/ring_style.rs`: private `neutral()` replaced by `color::neutral`
  (guard), the now-unused `classic` module removed, module gated on `feature = "gpui"`.

**Verification (Windows 11, rustc/clippy 1.99.1):**

- `cargo check --workspace --all-targets` — clean, no warnings.
- `cargo test` core 516, agent-core 931, ipc 11 + wire_format 38, ui 7 + catalog_parity 1,
  overlay 126 (13 in `ring::look`) — all pass.
- `cargo test -p openlogi-desktop` — 927/928; the one failure,
  `app::deeplink::tests::an_app_profile_link_opens_the_profile_the_selected_device_runs_the_app_under`
  (tab `ActionsRing` instead of `Keys`), **fails identically on pure `origin/master`
  `0cae2818`** — pre-existing upstream, not a fork regression.
- `cargo clippy … --all-targets -- -D warnings` on the six changed crates — clean with
  `-A clippy::double_must_use`. Without it clippy fails in `openlogi-hidpp/src/channel/raw.rs:32`,
  **also on pure upstream** with this toolchain (crate untouched by the fork).
- `ast-grep scan` (all upstream guards) and `typos` — clean.
- Not done: manual run on hardware, macOS/Linux builds (the fork's macOS/Linux code
  paths compile only there: `platform/motion/{macos,linux}.rs`, `placement.rs`).

**Open follow-ups (backlog):**

- Themes ignore upstream's ring **size** (Small/Medium/Large); the size row is shown for
  every theme. Either scale each theme's `DESIGN_EDGE` by size or hide the row for themes.
- Themes keep hit-tested hover; upstream's Classic aims by direction. Consider giving the
  themes direction aiming too (per-theme dead zone = hub radius).
- `ring/motion.rs::hex` duplicates the private `ring_style::hex`; export one.
- Separate fix branches not merged into the theme branch:
  `fix/capture-session-panic-recovery` (re-arm capture after a panicking session task)
  and `fix/windows-debug-main-stack` (2 MiB main stack for Windows debug builds) — both
  still absent from upstream; decide whether to send them upstream or carry them.
