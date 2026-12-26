# Memory safety in KRS

[Security architecture](security-architecture.md) · [Package boundaries](layout.md#dependency-rules) · [Threat tests](threat-model.md#review-matrix)

**Memory safety is the primary reason KRS chooses Rust.** Use
[ownership and borrowing](https://doc.rust-lang.org/book/ch04-02-references-and-borrowing.html)
to prevent dangling references and use after free. Safe indexing checks
bounds. Safe Rust rules out [data races](https://doc.rust-lang.org/nomicon/races.html)
assuming sound abstractions, dependencies and a correct toolchain.

An out-of-bounds index can still panic. Two correctly synchronized events
can still happen in the wrong order. A memory-safe kernel can grant the
wrong handle, miss a deadline or exhaust memory. Test those failures
separately.

## What the evidence says

| Source | What was counted | Implication |
| --- | --- | --- |
| [Microsoft Security Response Center](https://www.microsoft.com/en-us/msrc/blog/2019/07/a-proactive-approach-to-more-secure-code/), 2019, figure 1 | About 70% of vulnerabilities Microsoft assigned CVEs to each year in the reported data involved memory safety | Address this class at the language boundary from the start |
| [Chromium security team](https://www.chromium.org/Home/chromium-security/memory-safety/) | Around 70% of 912 high or critical security bugs affecting Stable since 2015 in that analysis involved memory unsafety. About half of those involved use after free | Treat reuse after cancellation, exit and restart as a first-class test |
| [Android engineering report](https://blog.google/security/rust-in-android-move-fast-fix-things/), November 2025 | The preliminary share for the Android platform fell below 20%. The team also describes a pre-release buffer overflow in unsafe Rust | The proportion varies by system and time. Keep guard pages and useful fault categories even in a Rust system |

These are different populations of security findings. None measures the
fraction of **all bugs** in other languages or predicts a 70% reduction for
KRS. KRS has no implementation or defect data. Track local evidence by
failure class, affected boundary and reproducer.

## Where unsafe operations may live

Default to safe Rust. Apply `#![forbid(unsafe_code)]` at the crate roots for
the kernel policy library, ABI definitions, protocol codecs, service logic,
Probe and host tooling. Keep exported entry symbols and raw syscall stubs
in the runtime. Only the guest hardware and boot adapters and the userspace
runtime may need narrow exceptions. Review each exception at its use.

| Boundary | Invariant the adapter must establish | Evidence before accepting it |
| --- | --- | --- |
| Boot handoff | The selected bootloader supplies valid backing. Bound all counts, copy descriptors into owned storage and reserve live pages | B1-MAP rejects count and offset overflow before allocation. B1-BOOT checks the actual handoff |
| Frame allocator and page tables | Track owner, mappings and pins. Keep user-writable frames separate from kernel objects. Remove aliases and invalidate translations before reuse | U1-MEM, U1-LOAD and U1-PAGING check zero fill, rounded overlap and access through a cached translation |
| Trap entry and runtime | Use owned stacks, preserve the documented register set and declare memory effects. Reject invalid return state | U1-ABI and U1-STATE exercise real entry, return and restricted instructions |
| User copy | Treat external memory as bytes. Verify the whole range and access mode, keep it stable, then copy page by page through the adapter | I1-COPY rejects a read-only final page without modifying the first page. I1-RACE checks cancellation and pin release |
| Reclamation | Retire the old operation before a frame or slot changes hands. Interrupts can interleave even on one CPU | I1-REPLY, R1-REUSE and R1-ROLLBACK exercise stale rights, reuse and partial launch failure |

For each exception document the caller, why safe operations cannot express
it, the validity, alignment, initialization and aliasing requirements, who
keeps them true across interrupts and failure, and how the resource is
retired. A safe interface must enforce its assumptions for **every** safe
caller. If a caller must uphold an unchecked condition, keep that operation
inside the reviewed boundary. The [Rust Reference](https://doc.rust-lang.org/reference/behavior-considered-undefined.html)
applies even inside an unsafe block.

## B1 stack review

The [verified guest builds](boot.md#reproduce-reviewed-b1-images) use the
`b1` profile with fat LTO and one codegen unit. For each variant inspect
the final executable, including all branches and the panic handler.
For example, inspect the longest path with GNU binutils.

```sh
cargo build --frozen --profile b1 --target x86_64-unknown-none --features inject-panic --bin krs-kernel
objdump -d -Mintel target/x86_64-unknown-none/b1/krs-kernel
```

For the [recorded ELFs](../tools/b1/reviewed.json), Limine supplies an
8-byte dummy return address. Entry subtracts `0xc18` (3,096 bytes),
restoring 16-byte alignment before calls. This includes the fixed map
buffer. The deepest ordinary call pushes a return address and saves
`rbx` in `free_pages`, adding 16 bytes for **3,120 bytes** total.

On deliberate panic the preceding calls have returned. The path through
`panic_default_msg`, `panic`, `panic_fmt` and `rust_begin_unwind` adds
four 8-byte return addresses and three 8-byte frame pointer saves.
The maximum is **3,160 bytes** of the default 65,536-byte bootstrap stack.
There are no indirect calls, recursion, dynamic stack adjustments or
stack-using inline assembly on these paths. Interrupts remain masked.
Unexpected processor exceptions before IDT setup invalidate the trial.
Recheck this manual bound whenever the ELF changes, including after a
toolchain change. It does not cover debug builds or future U1 stacks.

## U1 memory probe stack

The [reviewed](../tools/b1/reviewed.json) `u1-memory` image still uses
the 64 KiB bootstrap stack. The physical pool lives in usable RAM.
For this linked ELF the entry word, six saved registers and stack
adjustments of `0x1000` and `0xc28` consume 7,264 bytes. The largest
additional path is the call to `map_zeroed` with six register saves and
56 local bytes, followed by up to 40 bytes for the panic chain. The
conservative total is **8,192 bytes**. The indirect call slot at
`0xffffffff800050a8` resolves to the stackless `memset` routine.
The CR3 switch, load and restore use no stack. No interrupt nesting or
user transition is permitted here. Repeat the disassembly review with
`--features u1-memory` whenever this ELF changes.

## Ring 3 stack review

The [reviewed images](../tools/b1/reviewed.json) use a **4,608-byte**
bootstrap bound for the fifteen U1 Ring 3 guests and **5,632 bytes**
for the six I1 guests and both R1 guests. Including the entry word, reserve 3,712 bytes
for U1 entry, 4,496 for I1 and 4,480 for R1. Add up to 448 for staging and 144 for a
table operation, or 624 for the separate frame map capture. Allow another
128 for nested leaf and panic paths, including return addresses. ELF
validation uses 56 and 80 bytes plus two return addresses. Descriptor
setup includes two temporary pushes in at most 56 bytes.

Indirect calls resolve to stackless `memset` and `memcpy` and, in I1 and R1,
`memcmp` with 56 bytes and a call to a stackless helper. Slots below
are relative to the kernel base.

| Guest | Clear | Copy | Compare |
| --- | --- | --- | --- |
| U1 Ring 3 default | `0x51a8` | `0x51c8` | — |
| `u1-rollback` | `0x61a8` | `0x61b0` | — |
| `u1-ist` | `0x51b0` | `0x51d0` | — |
| `u1-stacks`, `u1-downgrade` | `0x61a8` | `0x61c8` | — |
| `i1-echo`, `i1-wait` | `0x8338` | `0x8340` | `0x8348` |
| `i1-rxtime`, `i1-timeout` | `0x9338` | `0x9340` | `0x9348` |
| `i1-queue`, `i1-death` | `0x9348` | `0x9350` | `0x9358` |
| `r1-restart` | `0x9358` | `0x9360` | `0x9368` |
| `r1-progress` | `0xdfe0` | `0xdfe8` | `0xdff0` |

Each task has a 16 KiB kernel stack with a 4 KiB guard. From aligned
RSP0 the hardware frame, normalized error and vector and 15 saved
registers occupy 176 bytes. Add the dispatch return address, up to
104 bytes for U1 dispatch, 808 for I1 or 680 for R1-REUSE and 384 for
callees including the panic chain. R1-PROGRESS uses 216 bytes for
dispatch, up to 424 plus a return word for the IPC adapter and another
384 for nested calls. Its trace arrays live in static storage. The I1 call path uses 120 bytes and a 144-byte closure
plus two return addresses. Reserve another 128 bytes for alignment and a terminal
kernel fault. The I1 copy temporarily selects a validated root with
interrupts masked. The stack stays mapped and the instruction block
uses no stack space. R1 clears the stopped Echo stack under its root
using `rep stosq` with the same exclusion and CR3 restoration. Its kernel
stack is cleared only from the supervisor’s separate stack.

Interrupt gates keep IF clear until `iretq`. Double fault, NMI and
default fatal gates use three separate guarded 16 KiB IST stacks.
Default fatal entry uses up to 48 bytes and exits in assembly. The
two diagnostic fixtures use 56 bytes for a normalized frame, eight
bytes of alignment and an eight-byte return address for a stackless
terminal handler. No nested recovery is supported. Recheck these
single-CPU bounds whenever a linked image changes.

## Kernel stack bounds

A safe Rust function can still exhaust a kernel stack. Budget the B1
bootstrap stack, each U1 thread's kernel stack and the [emergency stacks](security-architecture.md#exception-entry-and-failure)
separately. Include compiler-generated frames, the deepest reachable call
chain, saved registers, permitted interrupt nesting and error paths.
Use fixed owned storage for large boot maps and trace buffers. Keep growing
input sizes off the stack and avoid unbounded recursion.

Check the final linked build for stack adjustments, call chains, indirect
calls and assembly. Account for the entry frame and stack alignment before
calling Rust. The [freestanding target](https://doc.rust-lang.org/rustc/platform-support/x86_64-unknown-none.html)
uses the C calling convention without a red zone. Check all linked objects.
Keep unmapped guards on KRS-owned stacks. Check that a large allocation
cannot skip a guard in one step. Fail review if the maximum use of a
reachable path is unknown. A high-water measurement exercises only its
particular path. Recheck after compiler, feature, inlining or profile changes.

Sewell's [translation validation thesis](https://trustworthy.systems/publications/papers/Sewell%3Aphd.pdf),
§2.3.3, derives bounds from the binary and its callees. The [LLVM stack
probing analysis](https://blog.llvm.org/posts/2021-01-05-stack-clash-protection/)
explains the large-frame problem. These sources motivate checks. Neither
establishes a bound or compiler setting for KRS.

## Fault tests must have defined behavior

A test that constructs a dangling Rust reference or reaches
[`unreachable_unchecked`](https://doc.rust-lang.org/core/hint/fn.unreachable_unchecked.html)
has already violated the language contract. An optimizer may remove the
path that was supposed to generate evidence.

- Use numerical addresses, lengths and permissions in host fixtures.
  Exercise malformed inputs through the actual validation logic without
  ever turning rejected values into references.
- In the guest, put intentional hardware faults in tiny reviewed,
  architecture-specific test entry points in the userspace runtime. Use
  a fixed stimulus per fixture with no caller-selected address. Specify
  register and memory effects and check the final linked instructions
  against the [assembly rules](https://doc.rust-lang.org/reference/inline-assembly.html).
  Test code that might return must have a defined failure path if the
  expected fault does not occur.
- A deliberate user access violation, a syscall returning `BadAddress`
  and a kernel fault are three different observations. For the paired
  trial require the intended invalid-instruction trap from Echo after
  delivery of request 11. A panic, a different trap or a missing reply
  cannot substitute for it. Keep all other fault generators out of that
  image.

## A cancellation that could corrupt the next process

Imagine Probe is blocked with a reply destination spanning two frames.
Its deadline expires. A later reply arrives after the frames have been
reassigned. A range check at call entry alone would allow the old operation
to overwrite the next owner's memory.

1. At acceptance, bind the destination to the address space, access mode,
   frames and live call. Give its pin to the kernel call record. Keep the
   destination stable. Never make a Rust reference out of a syscall word.
2. At the [terminal transition](architecture.md#call-lifetime), serialize
   timeout, reply, exit and death. Check expiry and identity again before
   writing. A losing completion cannot touch the destination or install a grant.
3. Detach the call and retire the right before releasing the pin exactly
   once. Reclaim only when all owners, mappings, cached translations and
   pins permit it. User cleanup cannot be a prerequisite for kernel safety.
   Even safe Rust can [skip a destructor](https://doc.rust-lang.org/core/mem/fn.forget.html).
4. In the host fixture, force each terminal order, reuse the slot and
   present the old right. Require `StaleHandle`, unchanged new data, no
   extra wakeup and balanced pin counts. Separately check actual frame
   reassignment and isolation in the guest. Preserve per-run labels and
   counts, never raw pointers or memory contents.

## Review evidence

- For each build record the toolchain, target, feature set, lockfile and
  effective lint settings. Audit [unsafe attributes](https://doc.rust-lang.org/rustc/lints/listing/allowed-by-default.html#unsafe-code),
  assembly, linker inputs, native code and transitive dependencies separately.
  A crate lint covers that crate. [Lint caps](https://doc.rust-lang.org/rustc/lints/levels.html#forbid)
  can weaken enforcement. Reject an unexpected cap on project crates.
- Keep a list of reviewed exceptions with the operation, invariant, owning
  module and failure test. Require zero unexplained exceptions. Revisit
  them on dependency, toolchain, target or feature changes. A low line
  count alone says little about what an unsafe interface permits.
- Run host tests over checked arithmetic, parsers and lifetime transitions.
  Use [Miri](https://github.com/rust-lang/miri) where supported to look for
  undefined behavior in the paths exercised. It cannot establish soundness
  for every execution or validate real page tables and interrupt handling.
- Reject invalid inputs before mutation. Investigate a kernel panic as a
  failed trial. A process fault may be a planned test outcome. Diagnose
  memory corruption, a rejected address, and a stale but well-formed handle
  separately. Follow the [diagnostic routes](agent-debugging.md#find-the-first-relevant-file).

See the [paper review](research.md#rust-and-process-memory) for the research
behind these checks. All are proposed obligations for future builds.
