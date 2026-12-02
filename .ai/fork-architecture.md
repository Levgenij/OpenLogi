# Fork architecture — the Actions Ring theme layer

The fork lets each device pick how its Actions Ring looks. Upstream has one ring look
(plus a per-device **size**); the fork adds a per-device **theme**:

| `ActionRingTheme` | TOML name | Who draws it | Look |
|---|---|---|---|
| `Classic` (default) | `classic` | **upstream** `ring.rs`, unchanged | upstream's ring (floating slots, beam, tailed labels, direction aiming) |
| `InMotion` | `in_motion` | `ring/skin.rs` | captioned pills over animated HUD arcs |
| `Obsidian` | `obsidian` | `ring/obsidian.rs` | dark glass cards around a signal hub, pointer-lit halo |
| `Porcelain` | `porcelain` | `ring/porcelain.rs` | ceramic discs on a light platter, needle hub |
| `ObsidianSignal` | `obsidian_signal` | `ring/obsidian_signal.rs` | Obsidian's cards on an opaque graphite chassis |

Config: `[devices."<device-key>".action_ring] theme = "porcelain"` (next to upstream's
`size`, `enabled`, `haptics`). A missing key means `Classic`, so an upstream config file
loads unchanged and a fork config with `theme = "classic"` behaves exactly like upstream.

## Data flow

```
config.toml ──► openlogi-core ActionRingConfig.theme
                     │                           ▲
                     │ agent reads               │ GUI writes (AppState::commit_action_ring_theme
                     ▼                           │  → Config::set_action_ring_theme)
openlogi-agent-core  ActionRingSessionSpec.theme │
  (orchestrator copies ring.theme)               │
                     ▼                           │
openlogi-ipc  ActionRingInvocation.theme ────────┼──► openlogi-overlay
  (tarpc/bincode, wire-appended field)           │      RingLook::from(theme)
                                                 │      Classic → upstream render
openlogi-desktop  theme picker + themed preview ─┘      others  → ring/look.rs render_themed
        both read sizes/colours from openlogi-ui::ring_style (fork-only)
```

The OS **reduce-motion** preference is a second fork feature that the themes depend on:
`platform/motion*.rs` reads it before every ring opens (`NSWorkspace` / `SystemParametersInfoW`
/ `gsettings`), `session::settle_latest_invocation` races that read against newer ring
requests, and GPUI's `cx.reduce_motion()` then switches the themes' animations off.

## Fork-only files (edit freely, never conflict with upstream)

| File | What it owns |
|---|---|
| `crates/openlogi-overlay/src/ring/look.rs` | **the layer's hub**: `RingLook`, `WindowEdge` / `panel_edge` (how big a themed window is and when it shrinks), `close()` with exit animation, `hover_slot()`, `slot_caption()`, `render_themed()`, theme tests |
| `crates/openlogi-overlay/src/ring/{skin,obsidian,obsidian_signal,porcelain}.rs` | one theme each: its `Motion` clocks, `Frame`, panel builder, layout fitting |
| `crates/openlogi-overlay/src/ring/motion.rs` | easing, springs, arcs, shadow blending shared by the themes; `EXIT` duration |
| `crates/openlogi-overlay/src/platform/motion.rs` + `motion/{linux,macos,windows}.rs` | OS reduce-motion read |
| `crates/openlogi-ui/src/ring_style.rs` | every theme's resting sizes/colours, shared by overlay and GUI preview (gated on the `gpui` feature, like `color`) |
| `crates/openlogi-desktop/src/features/action_ring/themed_preview.rs` | the theme `Select` (`ThemeOption`, `theme_select`, `theme_row`) and the still previews of the four fork themes |
| `.ai/**` | this documentation |

## Hooks in upstream files (keep each one small)

These are the only places upstream code knows about themes. On every sync, re-check each
one against the new upstream file.

| Upstream file | Hook |
|---|---|
| `openlogi-core/src/binding/action_ring.rs` | `enum ActionRingTheme` (+ `ALL`) after upstream's `ActionRingSize`; `ActionRingConfig::theme` field after `size`; `theme: Classic` in `Default`; theme TOML tests |
| `openlogi-core/src/binding.rs` | `ActionRingTheme` in the `pub use action_ring::{…}` list |
| `openlogi-core/src/config/per_device.rs` | `Config::set_action_ring_theme` right after `set_action_ring_size` |
| `openlogi-agent-core/src/action_ring.rs` | `ActionRingSessionSpec::theme` after `size`; copied into the invocation; test spec |
| `openlogi-agent-core/src/orchestrator.rs` | `theme: ring.theme` after `size: ring.size` |
| `openlogi-ipc/src/ipc.rs` | `ActionRingInvocation::theme` **last**; the `/// v47:` history line; `PROTOCOL_VERSION` |
| `openlogi-ipc/tests/wire_format.rs` | version pin; invocation golden with the trailing theme byte; `ActionRingTheme` variant goldens |
| `openlogi-desktop/src/state/action_ring.rs` | `AppState::commit_action_ring_theme` after `commit_action_ring_size` |
| `openlogi-desktop/src/features/action_ring.rs` | `mod themed_preview;`, the `theme_select` field, `ring_preview` → `themed_preview::ring_preview(theme, …)`, `ring_switches(…, &theme_select, …)` + `theme_row` |
| `openlogi-overlay/src/ring.rs` | `mod look; mod motion; mod <themes>;`, `look: RingLook` field, `RingLook::from(invocation.theme)`, `slot_caption()` call in `panel()`, early `return self.render_themed(…)` in `Render`, trailing `.into_any_element()`, `theme: Classic` in the test invocation |
| `openlogi-overlay/src/main.rs` | `WindowEdge::for_invocation(&invocation)` instead of upstream's `Geometry` edge; the reduce-motion settle before each open |
| `openlogi-overlay/src/session.rs` | `settle_latest_invocation` and its tests (appended) |
| `openlogi-overlay/src/platform.rs` | `pub(crate) mod motion;` |
| `openlogi-overlay/src/platform/placement.rs` | `capture`/`positioned_window` take `WindowEdge`; `edge.fit(display)` |
| `openlogi-overlay/src/platform/windows.rs` (+ `windows/native.rs`) | `edge: WindowEdge` field; shrink branch in `bounds()`; fork tests appended at the end of `mod tests` (upstream tests stay verbatim) |
| `openlogi-overlay/src/tests.rs` | `theme: Classic` in `test_invocation()` |
| `openlogi-overlay/Cargo.toml` | `NSWorkspace` feature of `objc2-app-kit` |
| `.agents/rules/objc-ffi.md` | `platform/motion/macos.rs` in `paths` and in the FFI inventory table |
| `crates/openlogi-ui/src/lib.rs` | `#[cfg(feature = "gpui")] pub mod ring_style;` |
| `Cargo.toml`, `.cargo/deny.toml` (`themes` only) | `async-hid` from `https://github.com/AprilNEA/async-hid` at `644340fa` (the Win32 pending-flag fix, AprilNEA/async-hid#4, not yet on crates.io) instead of the crates.io `=0.5.3-openlogi.1`; that URL in `allow-git`. On a sync, keep this line unless master already locks `0.5.3-openlogi.2` or later |
| `.claude/CLAUDE.md` (`themes` only) | `@../.ai/README.md` import after upstream's `@../AGENTS.md` |
| `crates/openlogi-ui/locales/*.toml` (all 24) | `theme`, `theme_description`, `theme_classic`, `theme_in_motion`, `theme_obsidian`, `theme_porcelain`, `theme_obsidian_signal` right after upstream's `size_large` in `[action_ring]`, same order in every catalog (`catalog_parity` test) |

## Behaviour contract of a themed ring

- **Hover is hit-tested**, not aimed: a theme slot's `on_hover` calls `hover_slot(slot, hovered)`.
  Entering sends `OverlayCommand::Hover { slot: Some(_) }`; leaving the hovered slot sends
  `Hover { slot: None }` (upstream's v45 unhover), so a held trigger released between slots
  chooses nothing. Classic keeps upstream's direction aiming and dead zone.
- **Clicks**: a slot click (`cx.stop_propagation()` + `close(Activate)`) plays the theme's
  exit then closes; a background or hub click is `close(Cancel)`; a **right click**
  anywhere cancels at once (upstream behaviour, re-wired in `render_themed`).
- **Exit animation**: `close()` sends the command, hides every window of the session,
  waits `motion::EXIT`, then dismisses. Reduce-motion skips the exit.
- **Size**: themed windows are their `DESIGN_EDGE` (`ring_style::<theme>::DESIGN_EDGE`) and
  shrink to the display's shorter side; Classic is upstream's `Geometry::of(size).window`
  and never shrinks. Upstream's ring **size setting does not scale the themes yet** — a
  known gap, see the backlog in [sync-log.md](sync-log.md).
- **Wayland** (one covering window per display): `render_themed` keeps upstream's
  `RingPointer` rule — only the window that heard the pointer last draws the panel.

## IPC / wire format

Read `crates/openlogi-ipc/AGENTS.md` first. Fork-specific policy:

- The fork's only wire change is `ActionRingInvocation::theme: ActionRingTheme`, the
  **last** field, plus the `ActionRingTheme` enum (variant order = declaration order:
  `Classic=0, InMotion=1, Obsidian=2, Porcelain=3, ObsidianSignal=4`). Never reorder.
- `PROTOCOL_VERSION` = **upstream's current value + 1**, always (it is checked
  strict-equal, so a fork build and an upstream build of the same number would disagree
  on the wire without a version error). Keep the fork's history line as a separate
  `/// vN: …` entry after upstream's last one, and update the pin in
  `wire_format.rs`. When a sync brings a new upstream value, renumber the fork line.
- Fork GUI/agent/overlay are only compatible with each other; never mix a fork binary with
  an upstream one (the bundle ships all three together, so this only matters for dev runs).

## Verification entry points

```sh
cargo test -p openlogi-core action_ring          # TOML: theme names, defaults
cargo test -p openlogi-ipc --test wire_format    # wire goldens incl. the theme byte
cargo test -p openlogi-overlay ring              # upstream ring tests + ring::look themes
cargo test -p openlogi-overlay platform          # placement (Windows geometry tests run on any host)
cargo test -p openlogi-desktop action_ring       # editor layout + themed_preview
cargo test -p openlogi-ui locale                 # catalog parity (theme keys in all 24 catalogs)
cargo xtask ci ast-grep                          # upstream guards over fork code
```
