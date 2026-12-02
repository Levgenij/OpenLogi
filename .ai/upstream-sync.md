# Syncing upstream into the fork

Goal: bring every `origin/master` commit into the theme branch with **no regression in
upstream behaviour and none in the themes**. Merge, never rebase: the theme branch is
pushed, and a merge keeps the fork's history and needs no force-push.

## 0. Preconditions

```sh
git remote -v            # origin = AprilNEA/OpenLogi, fork = Levgenij/OpenLogi
git fetch origin --prune && git fetch fork --prune
git status               # clean
```

Read [sync-log.md](sync-log.md) — the last entry says which upstream commit was merged and
which decisions are still open.

## 1. Mirror master

```sh
git switch master && git merge --ff-only origin/master
git push fork master                # fast-forward only; if it is refused, stop and ask
```

## 2. Merge on a sync branch, in its own worktree

```sh
git worktree add -b sync/upstream-$(date +%F) ../OpenLogi-wt-sync feat/overlay-ring-skin-v2
cd ../OpenLogi-wt-sync
git log --oneline $(git merge-base HEAD origin/master)..origin/master -- \
  crates/openlogi-overlay crates/openlogi-ui crates/openlogi-desktop/src/features/action_ring* \
  crates/openlogi-core/src/binding/action_ring.rs crates/openlogi-ipc/src/ipc.rs
git merge --no-ff --no-commit origin/master
```

The `git log` line is the most useful single step: it lists exactly the upstream ring /
UI / IPC commits the fork's hooks must absorb. Read each one's message before resolving.

## 3. Conflict playbook

Almost every conflict is "both sides appended at the same anchor". The resolution is
**upstream's text first, the fork's after it**, then fix whatever both halves share.

| Where | Typical conflict | Resolution |
|---|---|---|
| `use …::{…}` lists | both added a name | union of both lists |
| `ActionRingConfig` / `ActionRingInvocation` / `ActionRingSessionSpec` fields, `Default`, constructors | upstream added a field where the fork's `theme` sits | upstream field, then `theme` (always last) |
| `ActionRingTheme` enum vs a new upstream enum at the same place | both added a type | upstream type + its `impl` closed, then the fork enum |
| `per_device.rs` / `state/action_ring.rs` setters | upstream added a setter after `haptics` | keep **both** functions whole (upstream's first). Do not let a 3-way tool keep only the shared body |
| `ipc.rs` `PROTOCOL_VERSION` | both bumped / documented | upstream's history verbatim, then `/// v{upstream+1} (fork): …`, constant = upstream + 1 |
| `wire_format.rs` | version pin; invocation golden | pin = fork value; golden = upstream's bytes **plus** the theme byte at the end (`…01` for `InMotion`) |
| `locales/*.toml` (24 files) | both added keys after the same key | upstream keys, then the 7 fork theme keys; identical order in every file |
| `overlay/src/ring.rs` | upstream reworked the ring | **take upstream's file whole**, then re-apply the hooks listed in [fork-architecture.md](fork-architecture.md#hooks-in-upstream-files-keep-each-one-small-and-marked-fork). Never hand-merge rendering code: Classic must be byte-for-byte upstream |
| `desktop/src/features/action_ring.rs` | upstream reworked the editor | same: take upstream's file, re-apply the hooks; the themed preview lives in `themed_preview.rs` |
| `overlay/src/platform/{placement,windows,windows/native}.rs` | upstream changed what sizes the ring | take upstream, keep its tests verbatim, swap its edge type for `WindowEdge`, re-add the `shrinks` branch and the fork tests at the end |

`git rerere` is enabled in this clone, so a hunk resolved in an earlier sync is
re-applied automatically ("Resolved … using previous resolution"); still review it.

Helpers that worked: resolving hunks with a small script ("theirs then ours" per hunk) for
the mechanical ones, and `git show origin/master:<file> > <file>` + re-applying hooks for
the reworked ones. After any scripted resolution, **grep the file**: a setter whose
signature conflicted but whose body did not gets silently mangled.

## 4. Adapt the layer to what upstream changed

After the textual merge, check each upstream ring/UI change for a semantic effect on the
themes — these do not show up as conflicts:

- **New interaction semantics** (e.g. v45 release-to-select needed `Hover { slot: None }`
  on leaving a slot): adapt `look.rs::hover_slot` / `render_themed`, not the theme files.
- **New `OverlayCommand` / invocation fields**: thread them through `look.rs`.
- **Renamed crates / APIs** (e.g. `gpui_component` → `gpui_kit::component`,
  `gpui_base` → `gpui_kit::base`): fix the fork-only files.
- **New ast-grep guards**: run `cargo xtask ci ast-grep`; upstream guards apply to fork
  files (the `ui-neutral-owner` guard once caught a private `neutral()` in `ring_style.rs`).
- **New `#[cfg(feature = …)]` gating** in `openlogi-ui`: `ring_style` follows `color`.
- **Invocation constructors in new upstream tests** need `theme: ActionRingTheme::Classic`.

## 5. Verify (narrow first, then the gate)

```sh
cargo fmt --all
cargo check -p openlogi-core -p openlogi-ipc -p openlogi-agent-core -p openlogi-ui \
            -p openlogi-overlay -p openlogi-desktop --all-targets
cargo test  -p openlogi-core -p openlogi-ipc -p openlogi-ui -p openlogi-overlay \
            -p openlogi-agent-core -p openlogi-desktop
cargo clippy -p openlogi-overlay -p openlogi-desktop -p openlogi-ui -p openlogi-core \
             -p openlogi-ipc -p openlogi-agent-core --all-targets -- -D warnings
cargo xtask ci ast-grep
```

Then, before pushing, follow upstream's [local gate](../.agents/rules/ci.md) scaled to the
affected graph. Manual smoke test on real hardware when possible: open the ring once in
each theme (Classic must look like upstream), hover → release a held trigger over a slot
and between slots, right-click to cancel, toggle the OS reduce-motion setting.

## 6. Land

```sh
git commit                           # merge commit: "Merge origin/master into the theme branch"
git switch feat/overlay-ring-skin-v2 && git merge --ff-only sync/upstream-…
git push fork feat/overlay-ring-skin-v2:feat/overlay-ring-skin   # fast-forward, no force
```

Append an entry to [sync-log.md](sync-log.md): the upstream commit merged, the
conflicts and how each was resolved, the verification that ran, and open follow-ups.
