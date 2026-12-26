# Architecture

[Overview](../README.md) · [File layout](layout.md) · [Recovery experiment](recovery.md)

**Proposed design.** A plugin is a native executable in its own address space.
The initial image contains a fixed set of executables. Starting a plugin means
creating a process with a small set of permissions. There is no kernel module
loader or runtime download step.

See the [execution model](security-architecture.md) for startup order,
supervisor limits and the checks required before running a plugin.

## One request through KRS

The following sequence describes the R1 design. The [current I1 guest](#echo-fixture)
uses fixed launch grants without a supervisor. The [R1 restart fixture](recovery.md#restart-fixture)
uses a separate supervisor with preallocated child slots.

```text
Userspace
  Probe ── resolve "echo" ──► Supervisor ◄── ready ── Echo
  Probe ─────────────── call / reply ──────────────► Echo
  Heartbeat ── periodic tick ──► dedicated trace buffer
────────────────────────── system calls ───────────────────────
Kernel
  Address spaces · threads · timer · endpoints · handles
  Fault delivery to supervisor · test trace collection
```

1. The kernel validates the boot data, reserves the module pages and starts
   the supervisor for R1. It gives the supervisor one launch handle per approved
   template. Each template binds its image, rights ceiling and resource pool.
2. The supervisor creates an endpoint for Echo. It gives Echo the receive
   right and a one-use channel to signal readiness. It registers the endpoint
   only after the current instance signals ready and the kernel accepts
   publication for that live instance.
3. Probe asks the supervisor for Echo. The kernel installs a call-only
   handle in Probe during the lookup reply. The supervisor retains the
   authority to revoke the endpoint.
4. Probe calls Echo directly through the kernel. Echo receives a copied
   message and a one-use reply right. A reply completes the waiting call.
5. If Echo faults, the kernel stops it, invalidates the instance's endpoint,
   wakes affected callers and queues a fault record for the supervisor.
   The [recovery protocol](recovery.md) determines what happens next.

Heartbeat has its own timer wakeups and trace storage. It never performs a
lookup or calls Echo. It still shares CPU time and kernel resources, so the
experiment measures scheduling delays as well as continued progress.

## Ownership and failure boundaries

| Owner | Responsibilities | Failure behavior |
| --- | --- | --- |
| Boot adapter | Translate Limine data into validated memory ranges and module descriptors | Stop before reporting boot success if required data is invalid |
| Kernel | Enforce mappings, schedule threads, check rights, bound IPC and report faults | A kernel panic fails the entire run |
| Supervisor | Choose images, grant rights, publish names, reap children and limit restarts | A supervisor fault fails the run |
| Echo | Validate a request and return its payload | A fresh instance starts with empty state |
| Host runner | Launch QEMU, enforce a wall-clock timeout and save evidence | Use the [ordered boot verdicts](boot.md#boot-verdicts). Preserve confirmed failures with partial evidence |

The boot chain, kernel and supervisor are trusted for the first experiment.
Treat every plugin message, length, handle and userspace address as untrusted.
The supervisor can withhold service or launch approved roles in the wrong
order. The kernel must reject an attempt to pair one role's image with
another role's rights. Supervisor recovery is outside the first experiment.

## Boot memory map

The [B1 library](../kernel/src/memory/map.rs) takes a sorted slice of map
entries and a separate sorted slice of occupied physical byte ranges.
It rejects empty or reversed intervals and counts only whole 4 KiB pages
untouched by boot objects. It returns a count without granting any frames.
The future adapter must classify unknown entries as reserved.

After the [Limine handoff](boot.md#handoff-to-the-kernel), B1 uses only
`USABLE` ranges for allocation. Keep bootloader-reclaimable
memory reserved while the boot stack, tables or responses may reference
it. Retain all other ranges, including unknown types, as reserved. Work
with half-open physical intervals and checked addition for every end.

| Synthetic input | Required result |
| --- | --- |
| Two adjacent usable pages outside occupied ranges | Accept and count each page once |
| One unaligned reserved range beside a disjoint usable page | Accept and preserve the reservation |
| Only usable pages are already occupied by the boot image | Reject, with no frame exposed |
| Two overlapping reserved ranges alongside a valid usable page | Accept and keep the union reserved |
| Usable or bootloader-reclaimable range overlapping any other entry | Reject before allocating |
| Unaligned usable or bootloader-reclaimable base or length | Reject |
| End address overflow, unsorted entries, missing map or no usable pages | Reject |

Validate all entries before exposing any frame. Check the maximum prior end
when scanning sorted intervals. An intervening short reserved range can
hide a longer one. For example, reserved `[0, 16384)`, reserved `[4096, 8192)`
and usable `[8192, 12288)` must fail. See the [protocol notes](research.md#boot-and-observation).

## Private frame and page table probe

The [frame allocator](../kernel/src/memory/frames.rs) validates the entire
boot map and finds a contiguous run in a usable entry below 4 GiB. It
skips frame zero and every page intersecting an occupied interval.
The supervisor-only `u1-memory` fixture uses 12 frames (48 KiB). The loader already reserves
its live objects in the map. No other allocator is active.

The [table builder](../kernel/src/memory/paging.rs) assigns each frame to
Probe or Heartbeat. Each new mapping gets a zeroed frame. The caller can
choose a permitted virtual page and read-only or read-write access. It
cannot supply a physical address or request execution. Check capacity for
every missing level and the data page before changing a table. Unmapping
a leaf releases its frame. Destroying the inactive root releases all
remaining frames, including intermediate tables.

The [supervisor probe](../kernel/src/arch/x86_64/paging.rs) borrows the
live upper half from Limine with user access cleared at the root. Its
private lower halves use four levels and non-global, non-executable 4 KiB
leaves. The probe checks supervisor write protection and execute disable.
It rejects global pages, PCID, five-level paging and SMAP. Each sample
loads CR3, reads one word and restores the boot root before Rust can edit
the tables or reuse memory. All samples run on one CPU with interrupts
masked. The bootloader's direct map remains accessible to the kernel.

| Required serial line | Check completed |
| --- | --- |
| `KRS_U1_ROOTS_OK` | Address `0x400000` returned distinct expected words under the two roots |
| `KRS_U1_REUSE_OK` | Heartbeat received Probe's marked frame, all 4 KiB were zero and the CPU read zero |
| `KRS_U1_REMAP_OK` | The same address in the same root resolved to a replacement frame after unmapping and all frames were recovered at teardown |

The [runner](../tools/b1/verdict.py) requires these lines in order followed
by the ordinary boot marker, QMP shutdown and exit 33. Run the
[host and guest checks](../AGENTS.md#checks-available-now) for changes.
These supervisor reads run separately from the user-mode tests.

## Ring 3 fixtures

The [launcher](../kernel/src/arch/x86_64/users.rs) requests the image base
from Limine. It validates two embedded static ELFs for [Probe](../kernel/src/user/probe.S) and [Heartbeat](../kernel/src/user/heartbeat.S)
and uses 64 private frames for the two roots, tables and user pages. Each
task gets RX text at `0x400000` and a 64 KiB RW/NX stack ending at
`0x80000000` above an unmapped guard. Only Heartbeat maps `0x600000`.
Both roots share a supervisor subtree for the kernel image with separate
RX, R/NX and RW/NX pages and no direct map. The spin and stack timer guests also map the
local APIC. The switch requires WP and NXE, with PCID and PGE off.

Every guest maps the [QEMU HPET](https://raw.githubusercontent.com/qemu/qemu/master/include/hw/timer/hpet.h)
uncacheable and supervisor-only. The [clock adapter](../kernel/src/arch/x86_64/users/time.rs)
requires a 64-bit counter and a 10 ns period. It enables the main
counter on first use. The [clock checks](../kernel/src/process/clock.rs)
retry split reads up to three times and reject overflow or a backward
sample. This clock measures guest time within one boot.

Heartbeat samples the clock, writes its stack and private page and calls `tick` with a
counter of one. The [dispatcher](../kernel/src/arch/x86_64/users/dispatch.rs)
identifies the caller by CR3 and exact kernel stack frame. Only Heartbeat
can emit ticks. In each fault run Probe first tries the same call and
must receive status 4. The [state machine](../kernel/src/process/entry.rs)
requires that denial before accepting a user fault. Before the call,
Probe checks that all general registers except its stack pointer start
at zero.

| Guest | Required evidence |
| --- | --- |
| `u1-kernel` | Probe reads `0xffffffff80000000`, page fault code 5 |
| `u1-foreign` | Probe reads `0x600000`, page fault code 4 |
| `u1-readonly` | Probe writes its RX text at `0x400000`, page fault code 7 |
| `u1-spin` | A one-shot local APIC interrupt catches Probe with a nonzero loop counter and no syscall |
| `u1-vector` | SSE2 `pxor` with CR0.TS set raises device-not-available at `0x400200` |
| `u1-port` | Reading port `0x80` raises general protection with error zero at `0x400200` |
| `u1-unknown` | Probe verifies status 1, zero results and six preserved arguments before the kernel read fault |
| `u1-clock` | Two successful clock calls with strictly increasing values before the kernel read fault |
| `u1-return` | Probe calls from the stack guard and the kernel refuses to restore that frame |
| `u1-rollback` | Before the first tick, failed staging releases all frames. The retry runs the kernel read case |
| `u1-guard` | Probe reads its unmapped guard at `0x7ffef000`, page fault code 4 |
| `u1-stacks` | Heartbeat syscall, Heartbeat timer, first tick, Probe syscall and Probe preemption in order |
| `u1-kguard` | Kernel load from Probe’s supervisor guard, fault code 0 on IST3 and terminal exit 37 |
| `u1-ist` | CPL0 software interrupt `0x81` on IST1 and terminal exit 37 |
| `u1-downgrade` | A second write to `0x800000` after revocation raises page fault code 7 |

The two terminal fixtures inject their events while handling Probe’s
denied tick. The [handler](../kernel/src/arch/x86_64/users/traps.rs)
checks saved CS, vector, error and exact stack location. The kernel
guard case also checks CR2. Neither terminal guest may resume Heartbeat
or print a success marker. The timer fixture checks CR3 and exact
frame address on each entry and resumes Heartbeat with its registers
preserved after its interrupt.

The downgrade fixture gives Probe one private RW/NX scratch page.
After Probe writes 42, the denied tick provides a kernel entry point.
Through a supervisor-only NX mapping of the leaf table the kernel
requires the accessed and dirty bits, clears write permission and
executes `invlpg` on the sole CPU. Same-task returns keep CR3 unchanged.
Probe must still read 42 before attempting to write 43. In a temporary
QEMU build omitting invalidation, the write succeeded and reached the
failure instruction at `0x400208`. The runner rejected that attempt.

The kernel checks the vector, saved privilege and error code along with
the page address or restricted instruction site before reporting a fault.
For a recoverable user fault it stops scheduling Probe and switches
to the original Heartbeat root and stack. Heartbeat checks its saved register and tick return values.
On its next clock call, the [cleanup path](../kernel/src/arch/x86_64/users/resources.rs)
checks the active root and revokes Probe's root. A temporary supervisor
window maps one inactive frame at a time with execute disabled. The
kernel invalidates the window on each change, clears and reads back
every frame and releases ownership only after all checks succeed.
Failure leaves the allocation unavailable and ends the guest.

The kernel expects 23 recovered frames or 25 when Probe has an extra
page and table in the downgrade or single-client Echo guest. Two clients
release 48 frames together. The kernel clears each stopped client’s kernel stack and emits
`KRS_PROBE_RECLAIMED`. Heartbeat must still see advancing guest time,
its original stack word and private data before its second tick.
For these recovery runs the runner requires the exact ordered markers,
QMP shutdown and exit 33.
An unexpected trap fails the guest. This fixed sequence leaves general
scheduling, dynamic process reuse and the remaining
[privilege tests](security-architecture.md#before-user-entry) open.

## Echo fixture

The `i1-echo` guest validates three fixed ELFs and reserves a 96-frame
arena. [Probe](../kernel/src/user/client.S) and [Echo](../kernel/src/user/echo.S)
start with local handle 1 in `rdi`. The [endpoint](../kernel/src/ipc.rs)
and [adapter](../kernel/src/arch/x86_64/users/ipc.rs) bind authority to
the task identified by CR3 and its kernel stack. Probe can call and
close. Echo can receive and use a fresh reply right once. Heartbeat has
no endpoint grant. Closing the call handle or stopping Probe revokes it.

Probe tries to receive, supplies a destination crossing from its private
RW page at `0x3ff000` into RX text, submits 65 bytes and supplies an
expired deadline. It requires the documented errors and compares the
whole rejected 64-byte destination. It then calls with zero and 64 bytes.
The [buffer checks](../kernel/src/ipc/buffers.rs) rely on the immutable
launch layout and validate both ends before copying. Stack buffers span
two pages. Request data is snapshotted before switching to Echo.

The kernel rejects Echo’s forbidden grant and oversized reply. Echo
retries with the original right. The kernel copies the returned bytes under
the caller’s root, restores Echo’s root and resumes Probe. On its next
activation Echo verifies the consumed right is stale. Probe checks all
returned bytes, closes its handle and verifies a later call is stale.
It faults on its guard so the independent Heartbeat checks cleanup.

Five more guests run [client](../kernel/src/user/race_client.S) and
[Echo](../kernel/src/user/race_echo.S) assembly on a single CPU. The two
dual-client cases reserve 112 frames and load the same client image into
two private roots with distinct kernel stacks. Each caller has its own
handle 1 and uses the same virtual reply address. The other cases use
96 frames. The kernel chooses the next task at fixed points in each test.

| Guest | Required behavior |
| --- | --- |
| `i1-queue` | Pause Echo. Reject the second call with `Busy`. Drain the first, retry the second and check each client's own bytes. |
| `i1-wait` | Block Echo on an empty queue. Deliver directly on arrival and issue one reply right. |
| `i1-rxtime` | Interrupt a spinning Probe, expire Echo's wait and verify the untouched destination. A second wait succeeds. |
| `i1-timeout` | Interrupt a spinning Echo after delivery. Wake Probe with `TimedOut`, reject the old reply and complete a fresh call. |
| `i1-death` | Fault Echo on its guard with one delivered and one queued request. Both callers check `PeerDied`, untouched buffers and revoked grants. |

The [waiter](../kernel/src/ipc/waiter.rs) checks the queue and registers
the destination under one exclusive borrow with interrupts masked.
A committed wake stays available until taken. The two timer cases use
local APIC interrupts to sample HPET against a 50 ms deadline. The death
case stops Echo and retains its frames until shutdown. Replacement and
reuse of the dead service run separately in [R1](recovery.md#restart-fixture). See [I1 status](roadmap.md#i1).

### IPC resource accounting

At launch the [frame map](../kernel/src/ipc/resources.rs) records the
physical bases of writable stack pages and Probe’s scratch page. The
fixed mappings stay private and immutable throughout IPC. Each live call,
blocked receive or successful receive awaiting pickup holds its destination
through its slot. A 64-byte destination pins one or two frames even for
an empty reply. The maximum is six frames across two calls and one wake.
The adapter completes copies under interrupt exclusion before auditing
the slots or switching tasks.

The guest checks usage after each IPC syscall and relevant interrupt.
It requires a peak of two pinned frames for `i1-echo` and `i1-death` and
one for the other fixtures. It emits `KRS_IPC_DRAINED` only after checking
that queue entries, reply rights, logical deadlines, pending completions
and pins are all zero, before client exit could cancel outstanding work.
A missing mapping or failed check stops the guest. This accounting depends
on static mappings. Dynamic remapping would require synchronization with
the frame allocator.

The [host tests](../kernel/tests/ipc_resources.rs) reuse an endpoint and
both client slots after death. The trusted launch transition refuses reuse
until old completions are drained. It issues a new local grant from the
same checked sequence as reply rights. Old call, receive, close and reply
handles are stale. Exhaustion returns `NoSpace`. Separate cases reassign
both physical pages of a reply buffer to another caller after reply,
timeout, caller exit or service death. The old right cannot authorize a
copy or release the new caller’s pins.

## Rules the kernel must enforce

- **Memory.** Start with one CPU, one thread per process and separate user
  page tables. Map code read-only and executable, data and stacks writable
  and non-executable. Reject writable executable mappings. Zero private
  frames before reuse. Keep kernel pages inaccessible from user mode.
  The [Rust safety rules](memory-safety.md) apply inside each address space.
  Validate the hardware boundary even for plugins written in safe Rust.
- **Scheduling.** Use timer-driven round-robin scheduling. Block callers
  waiting for a reply and wake them on reply, deadline or endpoint death.
  A busy plugin must be preemptible.
- **Authority.** A handle indexes a per-process table. Check the slot,
  generation, object type and requested rights on every use. Copy rights
  only through an explicit grant and only as a subset of the sender's
  transferable rights. Retire slots before generation wraparound.
- **IPC.** Start with one outstanding call per client and bounded endpoint
  queues. Capacity counts queued requests. A delivered call holds its own
  reply slot and no queue slot. Return `Busy` on queue saturation. Copy at
  most 64 bytes per message.
  Validate the complete user range with checked arithmetic before copying.
  Transfer handles separately from message bytes.
- **Faults.** Reserve space for one terminal fault per live child so a
  saturated request queue cannot block fault delivery. Tear down outstanding
  reply rights before recycling identifiers.

The service generation used in traces identifies an instance for observers.
Only a successful kernel handle check grants access.

## Initial grants

The [manifest](plugin-manifest.md) selects the role at image build time.
The [syscall ABI](syscall-abi.md) defines how processes use their handles.
The [threat model](threat-model.md) maps each boundary to a negative test.

| Holder | Authority | How it ends |
| --- | --- | --- |
| Supervisor | Launch fixed templates within per-role quotas, wait for events, stop a starting child, reap dead children and delegate call rights | Supervisor failure ends the run |
| Probe | Call its private lookup endpoint, use a non-transferable Echo call handle and report its own result in R1 tests | Close, endpoint death or process exit |
| Echo | Receive on its own endpoint, signal readiness once and reply once per accepted call | Use consumes one-shot rights. Death invalidates the endpoint and all derived handles |
| Heartbeat | Sleep until a timer deadline and emit its own tick | Process exit |

The supervisor may delegate only through the
[pre-authorized route](security-architecture.md#limit-the-supervisor).
At R1 the supervisor creates a separate lookup endpoint for Probe. Select
the permitted service names by the endpoint on which the request arrived.
Ignore any claimed caller identity in the payload. Only the supervisor can
grant handles in replies. A full destination table rejects the grant without
publishing a partial reply or leaking a reference. A new Echo always gets
a new endpoint, even if the kernel recycles the backing slot.

Separate the authority to delegate from the right being delegated. The
supervisor holds a restricted source for Echo calls. Only the supervisor
can ask the kernel to copy its call right to the original lookup caller.
The kernel derives the caller and route from the live reply right. At the
instant of installation check the source, destination, published instance
and requested rights together. An earlier successful lookup check cannot
authorize a later transfer after death.

## Call lifetime

An accepted call moves from queued to delivered to terminal. Under one
kernel critical section, the first terminal transition wins, detaches the
call and invalidates its reply right before waking a live caller. A reply
is bound to a particular call instance, independent of the request ID in
the payload. Use a monotonic guest clock inside the critical section. For a
live caller, `now >= deadline` takes precedence over delivery, a reply or
endpoint death even if the timer interrupt is pending. Check before each
transition. Discard any result for a caller that has already exited.

Snapshot request bytes on acceptance. A delivered request may already
have caused effects. Cancellation prevents a later reply or grant from
committing. It cannot roll back service work. Remove the call from every
queue and timer, release the reply slot and destination pin, and publish
at most one wakeup. Invalidate old rights before reusing storage.

| Forced order | Expected observation |
| --- | --- |
| Timeout before receive | Remove the queued call. Echo never receives it. A waiting receiver retains its own deadline |
| Reply one clock unit before the deadline | Commit once and ignore the subsequent timer |
| Reply or endpoint death at the exact deadline | Complete once with `TimedOut`. A reply attempt returns `StaleHandle` |
| Timeout after receive, then late reply | Caller gets `TimedOut` once. Reject the reply even if the caller has started another call |
| Reply committed, then Echo dies | Preserve the reply. Further calls on the original handle fail |
| Echo dies before deadline with queued and delivered calls | Complete both with `PeerDied` and reject old handles |
| Caller exits while queued or after delivery | Cancel the call, discard pending grants and release references without waking the dead caller |
| Lookup passed policy but Echo dies before grant commit | Install nothing. Reply without a binding or let the lookup time out |
| Lookup grant commits just before Echo dies | The caller may observe a successful lookup. Its handle is stale before the next call |

Exercise each order with controlled scheduling. After each case, check
that queue, reply, timer and pinned-frame counts return to baseline. For
both queued and delivered calls at once, use the [two-client test](roadmap.md#i1).
Drive caller exit by injecting a process-death transition into the host
state machine in both states. A single blocked thread cannot call `exit`
itself. Exercise the pending-grant variant on the host in R1. Run lookup
races when the supervisor and grant delivery exist.

### A waiter must see the event

A receiver checks an empty endpoint. A request becomes ready before the
receiver has registered to wait. If the producer sees no waiter and the
receiver then sleeps, useful work may stall until a timeout. On one CPU,
a timer can expose the same race. Make the final check, registration and
decision to block indivisible to competing transitions. A committed wake
before the switch must prevent sleep. Removing a queue must also resolve
its waiters. Recheck the condition and deadline on resumption.

For I1-RACE, use a bounded host model with two callers, one endpoint,
one queue slot, one delivery slot and a single reuse of each identity's
backing slot. Enumerate legal orders of check, wait registration, switch,
arrival, timeout, reply and death. Include a pending timer interrupt on
either side of the protected transition. Advance time explicitly and
dispatch every runnable participant. For each reachable state check that

- a live waiter with eligible work has a path to run without a second
  arrival, and no waiter is stranded on a retired queue
- each accepted call has one owner until it terminates, and each live
  client sees exactly one completion once its deadline is processed
- a late wake, timer or reply cannot change the reused slot, grant rights
  or release a new owner's frames.

First split the protected check and block in the model. Require a failing
schedule and save the shortest witness for replay. Then check the corrected
model. Compare the implementation's transitions with those expectations
once it exists. Record exploration bounds and any unexplored states. A
bounded model cannot establish unrestricted liveness.

The [host model](../kernel/tests/wait_model.rs) saves the split-check
witness `Check → Send(First) → Register → Switch`. It compares the endpoint
with an independent oracle over 7,560 orders of an advisory check,
registration, switch, two arrivals, two ordered clock steps, one reply
attempt and death. The receive expires at step one and calls at step two.
Each schedule runs from a fresh launch and after one joint reuse of the
endpoint and both clients, for 15,120 replays. The oracle checks slot
counts and physical pin identities after each transition. Reused runs
also inject stale operations and repeat expiry at the current time.
The model excludes independent process restarts, repeated receives
within a schedule and SMP.

Repeat for the supervisor's [combined wait](syscall-abi.md#acceptance-and-open-decisions)
at R1 and for any [faster IPC path](performance.md#where-to-spend-the-first-engineering-effort).
See the [Rust kernel concurrency study](research.md#ipc-and-lifetime).

## Deliberate limits

The initial target is x86_64 under QEMU with Limine boot modules. The kernel
uses Rust `no_std`. Assembly, page-table operations, interrupt entry and
user memory access need explicit safety review. Start with static resource
limits and keep their values in the experiment configuration.

Multiple CPUs, DMA-capable devices, persistent service state, live upgrades,
Wasm and third-party plugin distribution each introduce additional failure
modes. Revisit them after the first [acceptance tests](roadmap.md).
