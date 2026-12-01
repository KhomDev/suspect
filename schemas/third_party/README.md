# Third-party schemas (pointer + provenance)

`suspect` reads the priorart dossier format by its published schema and
re-implements what it needs; the three repos share no crate (P2R rule).

| File | Source | Commit | Licence |
|---|---|---|---|
| `priorart.dossier.v1.schema.json` | `github.com/KhomDev/priorart` `schemas/dossier.schema.json` | `f486d3afc0e7d5a2c61dfb092ce61acd14b69b93` (2026-11-27) | MIT |

Copied verbatim from the project-owned source so the format this repo validates
against is pinned here. Update the copy and this table together when priorart's
schema changes additively.
