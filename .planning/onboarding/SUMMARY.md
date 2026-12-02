# Onboarding summary — bilkrnl

**Date:** 2026-12-01
**Mode:** Non-interactive, docs-only (`--fast --text` style; manual artifact set, no GSD CLI projection)
**Base commit:** `a4ca9aa` · **Branch:** `sdd/gsd-onboard`

## Finding: `.planning/` was not absent

`next-arc.md` claimed "no `.planning/`", but `.planning/` was already tracked from a 2026-11-28 seed (last touched in `33cb55b`). It was stale (4 sealed jobs, 2A-only state, "uncommitted"). This pass **refreshed in place** rather than creating from scratch; history stays in git.

## Written / updated

| Artifact | Path |
|----------|------|
| Codebase map | `.planning/codebase/{STACK,ARCHITECTURE,STRUCTURE,INTEGRATIONS}.md` (updated), `{PATHS,VERIFY,DOCS}.md` (new) |
| Project / Requirements / Roadmap / State | `.planning/{PROJECT,REQUIREMENTS,ROADMAP,STATE}.md` |
| Config | `.planning/config.json` (unchanged; `commit_docs: false`) |
| Doc rows | `docs/CHECKPOINT.md` (one Done row), `docs/roadmap/next-arc.md` (GSD row + Done bullet) |

## Learned

- Crates: `bilkrnl-core` (contracts, `Vm`, `BilVm`, registry), `kernel` (UEFI + opt-in monitor), `softcpu` (MMIO wrap; C `bil_isa.c` is the sole body), `tools/{bil1asm,bilvis}`, `tests`.
- Two paths: SoftISA is default (7 jobs, all live under `SOFTCPU=1`); BilISA V1 has 3 goldens via host `BilVm` and no `EnclaveSlot`/C body yet.
- State: SoftCPU live **Done**; monitor Phase 2/5 shipped (ten job handles, attestation log); 3A M0 done; **M1 next, not done on `main`**.
- `--quick` = unit + goldens (incl. BilISA) + security + integration + system-host + kernel build + roadmap check + bil specs (SKIP w/o `bil`) + docs graphics refresh.
- Monitor "polish" has no defined scope yet — only the deferred list in `next-arc.md` Phase 2.

## Recommended next step

M1 is running elsewhere (`.worktrees/bilisa-m1`) — **do not start it via GSD here**; keep tracking it in that worktree and flip `M1-*` / ROADMAP when it merges.

For GSD-driven work in parallel, run from this repo root:

```text
/gsd-plan-phase   # scope "Monitor polish" (MON-04) — only GSD-plannable item that doesn't collide with M1
```

Otherwise continue M1 via its superpowers plan (`docs/superpowers/plans/2026-12-01-bilisa-m1-crucible-contract.md`).

## Concerns

- `refresh_docs` in `verify.sh` regenerates `docs/assets/*`; check `git status` after running it.
- Planning files duplicate CHECKPOINT/roadmaps; update them together (see `keeping-docs-in-sync`) or they drift again.
