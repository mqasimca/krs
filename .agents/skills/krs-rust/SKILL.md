---
name: krs-rust
description: Implement, refactor, test or review Rust in the KRS microkernel workspace. Use for module sizing, crate boundaries, no_std safety, kernel and service architecture, or coverage of KRS Rust changes.
---

# KRS Rust development

Resolve paths from the KRS checkout root. Start with `AGENTS.md` and the
relevant milestone in `docs/roadmap.md`. Check which paths actually exist.
For a review, report findings with locations, impact and a reproducing
case. Make edits when the task calls for them.

## Choose a boundary

Identify the invariant, its owner, the input that could violate it and the
observable result. Keep the decision, its public contract and its tests
easy to find from two or three files where practical.

Use `docs/layout.md` for dependency direction. Keep kernel decisions in the
safe `no_std` library. Pass in time, identities and resource limits explicitly.
Return decisions or effects for the guest adapter to apply once. Keep raw
boot data, device access and privilege transitions in guest adapters.
Keep service message interpretation in userspace and host tooling outside
the guest dependency graph.

For example, a new memory map rule belongs in `kernel/src/memory/map.rs`.
Exercise it through `kernel/tests/memory_map.rs` using numeric intervals.
A future boot adapter owns pointer validation and copying descriptors.
Never manufacture invalid Rust references to simulate a malformed handoff.

## Keep changes easy to navigate

Count physical lines after formatting. Use these as review prompts.

| Scope | Typical lines |
| --- | ---: |
| Rust implementation | 100–250 |
| Public interface or hardware adapter | 50–150 |
| Test file | 100–300 |
| Function | 10–40 |
| AGENTS.md when touched | 50–150 |

Use 250 lines as a soft source-file target. At 400 lines, review whether
parts change independently or require different dependencies or fixtures.
Split along those seams when that reduces context. Keep a cohesive state
machine together when separating it would obscure transition ordering.
Allow short modules. Avoid padding, mechanical slicing, unrelated cleanup
and exposing private helpers just to test them.

## Preserve Rust invariants

- Follow the pinned toolchain and workspace edition. Keep visibility narrow.
  Prefer owned state, borrowed slices and explicit lifetimes where needed.
  Introduce a trait when distinct implementations need a shared contract.
- Model exclusive states with enums and distinguish identities with types.
  Use typed errors for rejected inputs. Check arithmetic, conversions,
  bounds and capacity before committing changes. Test rollback for partial
  acquisition. Keep untrusted inputs off panic paths.
- Preserve `#![forbid(unsafe_code)]` in safe crates. For an allowed exception
  consult `docs/memory-safety.md`. Document the safety argument at the
  operation, including ownership, lifetime, alignment, initialization,
  aliasing and what maintains these across interrupts or failure.
- For authority changes identify the grant, enforcement point and revocation.
  Verify denial leaves permissions and resources unchanged.

## Verify the behavior

Start with the smallest failing case for a new rule or bug. For a refactor,
capture existing behavior first. Exercise success, rejection, exact limits
and neighboring values. Check state after failure. Use an independent
fixture or simple reference calculation for expected results.

Run the focused tests, then the applicable commands in `AGENTS.md`.
Use `cargo coverage` and the setup in `CONTRIBUTING.md` for the host suite.
Investigate missed lines, functions and regions. Preserve the 100% thresholds.
Review branch combinations and hardware assumptions separately. Report
changed paths, checks run, failures and remaining guest verification.
