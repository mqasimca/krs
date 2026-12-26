# Security architecture and execution model

[Architecture](architecture.md) · [Threat tests](threat-model.md) · [Paper review](research.md#paper-review)

**Recommended design for the first experiment.** Run one CPU in QEMU.
Load a fixed set of native Rust executables. Give each its own user address
space. Let a userspace supervisor start and replace instances within limits
set before boot. The kernel checks every transfer of authority.

The central question for review is practical. If Echo runs arbitrary machine
code, can it read Probe's stack, silence Heartbeat or give its replacement
more permissions? Each prediction below needs a negative test.

## Why this design

| Candidate | Benefit | Decision for KRS |
| --- | --- | --- |
| Native kernel extensions | Cheap direct calls | Reject for untrusted plugins. A faulty privileged extension could corrupt the recovery mechanism |
| Rust services sharing one address space | Fewer crossings and potential for efficient sharing | Useful for trusted components. Our threat model permits arbitrary user instructions and requires an independent memory boundary |
| Fixed images, separate processes and constrained restart | Reviewable initial permissions and a fresh address space after failure | Choose for R1. Pay for IPC copies and process creation, then measure them |
| Unrestricted runtime loading | Flexible third-party installation | Defer until provenance, revocation, upgrades and rollback have defined owners |

For a deployment that requires high assurance today, first evaluate hosting
the same services on an existing seL4 configuration with applicable proofs.
Building a new kernel makes sense here because the research includes how to
implement and measure the isolation boundary itself.

## Execution sequence

The [R1-REUSE guest](recovery.md#restart-fixture) implements the launch
order below with four embedded assembly executables. The supervisor has
fixed template selectors and a single lookup route. The manifest loader,
general wait and independent grant audit are still proposed.

1. **Build.** Use the [boot profile](boot.md#boot-inputs) for B1 and the
   fixed process lists for U1 and I1. For the paired R1 experiment validate the [manifest set](plugin-manifest.md),
   bind each role to one executable and check peak resource use.
   Save the image digest, tool versions and expected permissions with
   the trial. Keep the expected permissions as a separately reviewed test
   fixture. A builder comparing its own output with itself can miss a bug.
2. **Launch.** Run QEMU as an unprivileged host user with one virtual CPU,
   a read-only boot image, no network, shared host directories or device
   passthrough. Keep the monitor socket in a private run directory. Start
   paused and follow the [host observation sequence](boot.md#host-observation).
   Limit host CPU, memory and log storage. Use reviewed images only.
   QEMU TCG provides no host security boundary for hostile guests.
3. **Enter the kernel.** Validate the [boot map](architecture.md#boot-memory-map)
   and module bounds. B1 ends with the boot test. From U1, install kernel-owned
   tables, exception handlers, stacks and a preemption timer. Before user
   entry, require non-executable
   data support, supervisor-only kernel mappings and denied user port I/O.
   Keep interrupts disabled until their handlers and stacks are ready.
4. **Prepare each process.** Accept only the selected static executable
   format. Check segment arithmetic, file bounds, page-rounded overlap,
   user address limits and an executable entry point. Apply the
   [user entry checks](#before-user-entry). Reject writable
   executable pages and writable aliases of executable frames. Zero new
   frames and register state, leave a stack guard page unmapped and install
   only the intended initial handles. Make the thread runnable last.
5. **Bootstrap R1.** Start only the supervisor directly. It starts
   Heartbeat first, then Echo. After a valid readiness event it publishes
   Echo and starts Probe. A failed launch must unwind allocations and grants
   before any partial instance can run. U1 and I1 use the smaller fixed
   launch lists in the [roadmap](roadmap.md).
6. **Serve.** Probe uses its private lookup channel. After lookup, only
   Probe, the kernel and Echo participate in the call. A single supervisor
   thread waits on its allowed event sources and the next absolute deadline.
   Service pending child deaths before accepting another lookup. While
   replacement is delayed, answer lookups as unavailable. Never sleep on
   a restart timer alone.
7. **Recover or stop.** On death, the kernel closes the old endpoint before
   notifying the supervisor. Follow the [recovery protocol](recovery.md).
   Keep Heartbeat running. A kernel or supervisor fault ends the trial.
   Record the failure before starting a fresh VM for the next trial.

## U1 image profile

The [host validator](../kernel/src/process/image.rs) accepts static
little-endian x86_64 ELF64 executables with 1–16 program headers.
Load segments must be in ascending virtual address order with read-only,
read-execute or read-write permissions. Allow at most one optional
read-write `PT_GNU_STACK` declaration. Reject all other header types.
A valid entry must lie in file-backed executable bytes.

The initial fixture reserves the first 64 KiB and permits load ranges
in `[0x10000, 0x7ffef000)`. The next 4 KiB is a guard below a 64 KiB
stack ending at 2 GiB. These are the limits for the current fixed fixtures. The validator
reserves addresses only. The [guest launcher](../kernel/src/arch/x86_64/users.rs)
accepts a narrower subset with one RX page at `0x400000`. It maps the
stack and any role-specific data pages separately.

For example, text ending at `0x400400` and writable data beginning there
share a 4 KiB page. Reject this layout even though their byte ranges are
disjoint. Moving the data to `0x401000` with a matching file offset
resolves the conflict. The guest loader copies from the same immutable
bytes that passed validation.

## Before user entry

B1 can run entirely on the bootloader's mappings. U1 must establish its own
mapping and privilege invariants before the first user instruction.

1. Start with a narrow ELF64 profile for x86-64, little endian, static
   `ET_EXEC`. Bound the complete program header table before iterating.
   Reject unsupported features including interpreters, dynamic linking
   and executable stacks. Define the accepted header types and flags in
   the U1 fixture. Require at least one loadable segment.
2. For each `PT_LOAD` require `p_filesz <= p_memsz`, file and virtual ranges
   without overflow, valid alignment and matching file and virtual offsets
   modulo the page size and any declared alignment greater than one.
   Reject overlap after rounding to pages, collisions with the stack or
   guard and any entry outside executable file-backed bytes. Zero each
   new frame before copying its specified bytes, including all padding.
3. Check effective user, write and execute permissions at every level.
   Limine's higher half direct map can leave a writable alias to a frame
   even if its user mapping is read-only. Include kernel aliases in the
   check. Remove writable aliases before making code executable, keep
   data non-executable, enable supervisor write protection and reject a
   machine without execute-disable support. Reserve page tables and kernel
   stacks for supervisor use only. While private memory is the only user
   data model, reject a second user mapping of a private frame, even at
   another virtual address with the same permissions. Exercise this as
   a U1-PAGING variant before depending on disjoint [IPC buffers](syscall-abi.md#buffer-and-handle-contract).
4. Invalidate cached translations after any unmap, remap or permission
   reduction and before granting execute access or reusing the frame.
   Cover global and large-page aliases. A user address-space switch alone
   cannot establish this. Start with a single CPU, no tagged address-space
   reuse and no global user mappings. Test a cached writable alias after
   a downgrade and a virtual address remapped to a different frame.
   Also reassign a marked frame and verify zero fill in the new owner.
   Inspect the mappings and exercise the actual user access.
5. Install kernel-owned trap stacks and descriptors, deny user port I/O
   and restrict return flags. Initialize all exposed register state. Enforce
   the [extended-state restriction](syscall-abi.md#entry-and-return)
   on every switch. Only then allow the thread to run.

The [ELF and memory references](research.md#rust-and-process-memory)
explain the hardware and format assumptions. The static profile and the
stricter entry and overlap rules are KRS choices.

## Exception entry and failure

For the first x86_64 design, keep a small supervisor-only entry path
mapped in every active address space. Before leaving the boot mappings,
make the transition code, live stack, descriptor tables, TSS and exception
stacks accessible across the switch. Verify the new mappings before
retiring the old ones. Keep user entry and timer delivery disabled until
the kernel owns the full exception path.

- Set the TSS privilege stack pointer (`RSP0`) to the selected thread's
  kernel stack before entering userspace. Update the stack, current
  thread and address space together with maskable interrupts excluded.
  A non-maskable handler must tolerate an interrupted switch without
  relying on partially updated thread state.
- Give double faults a dedicated Interrupt Stack Table (IST) stack. Use
  a separate stack for non-maskable interrupts. Keep these reserved and
  guarded, with no shared top-of-stack for events that can nest. Document
  the nesting limit. Deny user software entry to exception gates. Only
  the [syscall gate](syscall-abi.md#entry-and-return) is user-callable.
- Attribute an ordinary user fault from the saved execution privilege
  and the active thread. A fault while the kernel was servicing Echo
  is a **kernel failure**, even if the address came from Echo. Never
  turn a kernel fault into `PeerDied` and resume the experiment.
- On a fatal kernel fault, stop scheduling. Attempt a bounded fixed
  diagnostic without allocation, waiting for a contested lock or
  trusting the failed stack. End the VM even if the record cannot be
  emitted. Do not unwind through an interrupt frame.

The [U1-ABI guests](architecture.md#ring-3-fixtures) check this path
with `u1-stacks`, `u1-guard`, `u1-kguard` and `u1-ist`. IST1 is tested
with a controlled kernel-only gate. A real double fault remains untested.

For U1-ABI, alternate processes and take a syscall and timer interrupt
from each. Check the expected stack owner with per-run labels. In separate
reviewed guests, compare an ordinary user guard fault with a kernel guard
fault and a controlled emergency-stack entry. Require the expected stack
label for the latter. A bare reset fails to demonstrate emergency handling.
Use [defined stimuli](memory-safety.md#fault-tests-must-have-defined-behavior)
and keep the tests out of timing images.

## Limit the supervisor

A launch handle identifies one immutable template containing an image,
permitted initial rights, resource limits and an instance limit of one.
The supervisor selects a template. It cannot pass arbitrary executable
bytes, child memory mappings or a new set of permissions. The kernel
stores object identities and permitted operations. Service names, TOML
parsing and restart decisions stay outside the kernel.

| Operation | Permitted | Must fail |
| --- | --- | --- |
| Launch | Start the approved image within its own reserved pool | Pair Echo code with Heartbeat rights, launch two live instances or borrow another pool |
| Publish | Enable delegation only for the live, ready instance | Enable a stale or unready instance |
| Grant | Install a call-only handle during a reply on Probe's bound lookup route | Transfer receive, management or further delegation rights |
| Wait | Block on owned lookup endpoints, child events and a deadline, waking on any one | Subscribe to another process's events or miss a pending death while sleeping |
| Stop | Terminate the supervisor's own starting child on failed readiness | Stop an unrelated process or treat a client timeout as permission to kill a running service |
| Inspect | Read child identity, fault category and resource counts | Map child memory or read arbitrary registers through a management handle |
| Replace | Reap the dead instance, construct new objects and restore the original ceiling | Inherit outstanding replies, stale mappings, private bytes or extra authority |

Bind the allowed transfer to the private lookup endpoint, destination process,
object and rights mask. On every grant check all four against the live
kernel objects, including the current instance. A supervisor may withhold
service. It remains trusted for availability, readiness policy and restart
count. Kernel checks should still contain an accidental over-grant.

## Bound interference

Preallocate child pools or reserve the full capacity before launch. Include
page tables, kernel stacks, handle slots, endpoint storage, trace buffers
and one fault record per child. Bound work per syscall. Reclaim large
objects in bounded batches with preemption points while the old instance
remains inaccessible. Delay replacement until cleanup completes.

Run three separate stress cases alongside Heartbeat. Spin in userspace,
repeat rejected syscalls, then saturate the lookup queue while Echo faults.
For the last case hold the supervisor before dequeue, fill the one-slot
lookup queue with Probe and trigger an independent Echo fault from the
fixture. Resume the supervisor. Require the death before the queued lookup
and no grant for the dead instance. Keep the forced hold out of the
notification delay by timing fault to kernel enqueue separately from
supervisor dispatch. Measure the largest tick gap and resource high-water
marks. Report an exceeded limit even if Echo eventually recovers. These
tests supplement the paired crash study. They cannot establish a worst-case
bound. If an actual CPU reservation becomes a requirement, design explicit
budget accounting for both client and server work before promising it.

## Review the Rust boundary

Keep the scheduler, permission decisions, range arithmetic and lifecycle
state machines in a host-testable library with `#![forbid(unsafe_code)]`.
Keep assembly, raw memory access, user copies and page-table mutation
behind small reviewed interfaces in the guest binary. A checked range
must remain tied to its address space and access mode until copying ends.
Never construct an ordinary Rust reference directly from a syscall word.

For each unsafe interface document who owns the frames, what prevents
concurrent mutation or unmapping, what happens on a fault and which safe
callers can reach it. Test failure paths before expanding the interface.
Follow the [memory safety plan](memory-safety.md) for the runtime, dependencies,
failure cases and review evidence. Kernel-owned records must support
cleanup after a service dies without running its destructors. Safe Rust
can still implement an incorrect permission check.

## Evidence before making security claims

At launch, after lookup, after death and after replacement, compare the
observed handles and mappings with the permitted set for that phase.
Record role, generation, object identity, rights and resource counts in
test builds. Identify frames and objects by per-run labels that change on
reuse. Compare effective mapping permissions, including all aliases of a
frame. Exclude raw addresses, payloads and private memory. Require
all mandatory grants and reject every unexpected grant. A count alone
cannot distinguish a call right from a receive right.

Check the [grant and rollback cases](plugin-manifest.md#handoff-and-tests)
with a deliberate failure after each allocation or provisional grant.
Before launch commits, verify that the partial child never ran. After
launch, a child may run while awaiting readiness. On startup failure,
verify it stopped before reclamation. In both cases require no binding,
no transient references and restored capacity. Run these checks outside the timed pair.

Keep separate verdicts for permission checks, continued service and measured
recovery. This study assumes a trusted boot chain and build environment.
Image digests identify runs. Authenticating images and preventing rollback
remain open deployment work.
