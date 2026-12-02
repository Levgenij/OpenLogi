# .ai — fork guide for agents

This repository is a **fork** of [AprilNEA/OpenLogi](https://github.com/AprilNEA/OpenLogi)
(`origin`) published as [Levgenij/OpenLogi](https://github.com/Levgenij/OpenLogi) (`fork`).
The fork adds one feature — **Actions Ring themes** — as a thin layer over upstream, and
its one standing goal is to **keep taking upstream updates without regressions**.

Everything here is fork-specific. Upstream's own agent contract still applies in full:
read [`AGENTS.md`](../AGENTS.md) and the scoped rules in [`.agents/rules/`](../.agents/rules/)
before touching an area. Where this folder and `AGENTS.md` disagree, `AGENTS.md` wins for
upstream code and this folder wins for the fork layer.

| File | Read it when |
|---|---|
| [fork-architecture.md](fork-architecture.md) | changing anything theme-related, or touching a file the fork hooks into |
| [upstream-sync.md](upstream-sync.md) | merging `origin/master` into the fork (the step-by-step procedure and conflict playbook) |
| [sync-log.md](sync-log.md) | before a sync, to see what the previous one decided; append to it after one |

## The five rules

1. **Classic is upstream.** `ActionRingTheme::Classic` must render, size and behave exactly
   like upstream's Actions Ring at the same commit. Never restyle Classic in the fork; if
   upstream redesigns its ring, Classic follows automatically.
2. **Fork code lives in fork-only files.** New theme code goes into the files listed under
   "Fork-only files" in [fork-architecture.md](fork-architecture.md). An upstream file may
   carry only a short hook (a field, a match arm, a call) marked with a `fork:` comment.
3. **Wire and TOML additions are append-only and go last.** Fork fields/variants are
   appended *after* upstream's, so an upstream append conflicts only textually and the
   resolution is always "upstream first, fork second". See the IPC section of
   [fork-architecture.md](fork-architecture.md).
4. **Respect upstream's guards.** Upstream's ast-grep rules (`cargo xtask ci ast-grep`)
   bind fork code too — e.g. `ui-neutral-owner` (greys via `openlogi_ui::color::neutral`),
   `gui-focus-ring-owner` (`focus_ring(pal)`), `gui-press-feedback-owner`.
5. **`fork/master` is a pure mirror of upstream.** It is only ever fast-forwarded to
   `origin/master`. Fork work lives on the theme branch (see below); never commit fork
   code to `master`.

## Branches

| Branch | Role |
|---|---|
| `master` / `fork/master` | mirror of `origin/master`, fast-forward only |
| `feat/overlay-ring-skin-v2` (pushed as `fork/feat/overlay-ring-skin`) | **the fork's product branch**: upstream + theme layer |
| `sync/upstream-YYYY-MM-DD` | short-lived branch where one upstream merge is resolved and verified |
| `fix/capture-session-panic-recovery`, `fix/windows-debug-main-stack`, … | independent fixes meant for upstream PRs, not part of the theme layer |
| `feat/ring-skin`, `feat/overlay-ring-skin`, `feat/ring-skin-*`, `local` | superseded experiments; do not build on them |
