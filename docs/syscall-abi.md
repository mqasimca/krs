# Syscall ABI

[Architecture](architecture.md) · [Threat model](threat-model.md) · [Milestones](roadmap.md)

**Draft v1 for x86_64.** These are proposed assignments for the first
experiment. The [U1 fixtures](architecture.md#ring-3-fixtures) implement
`clock` and `tick` at vector `0x80`. The [I1 guest](architecture.md#echo-fixture)
adds operations 16–19. Probe receives a call handle and Echo a receive
handle in `rdi` at launch. Both values are 1 in their respective tasks.
In the two-client tests the second Probe starts with `rsi = 1` as a
payload label. Authority comes from the active root and kernel stack.
The remaining initial general registers except RSP are zero.
An unimplemented operation returns `UnknownOp` (1) and clears both
result registers. The caller resumes without a scheduling change or new
authority. A Probe syscall with a bad stack pointer and otherwise valid
user context stops Probe after the denial check. Unexpected frame
corruption or a kernel trap fails the guest. Build the kernel and runtime together.
The current fixtures use assembly and the kernel’s architecture adapter.
The planned shared crates are `crates/abi` for numbers, `crates/runtime`
for wrappers and `crates/protocol` for service message formats.

## Entry and return

Use a user-callable interrupt gate at vector `0x80` for U1. Reserve
that vector before assigning device interrupts. Enter on a kernel-owned
stack. Keep the interrupt frame private and clear the direction flag before
running Rust. Validate the user instruction pointer, stack, selectors and
allowed flags before returning. Terminate the offending process on an
invalid return context.

| Register | On entry | On return |
| --- | --- | --- |
| `rax` | Operation number | Status code |
| `rdi`, `rsi`, `rdx`, `r10`, `r8`, `r9` | Arguments 1 through 6 | Original values |
| `rcx`, `r11` | Ignored | Results 1 and 2 |
| Other general registers | Caller state | Original values |

All words are unsigned 64-bit values. Zero unused arguments and unused
results. On error both results are zero. The runtime must declare the
result registers, flags and memory effects to the compiler. Do not expose
kernel addresses or uninitialized padding. Until context switching covers floating-point
and vector state, enforce that restriction in hardware and test a user
instruction that triggers the trap. Compiler flags alone cannot constrain
arbitrary user instructions.

## Proposed operations

Arguments are listed in register order. A dash means no argument or result.
Deadlines are absolute monotonic guest nanoseconds. An expired IPC deadline
returns `TimedOut` without enqueuing work. The same absolute call deadline
covers queueing, delivery and reply. The receiver's wait deadline is
independent. A timed-out receive consumes no request or reply slot.

| ID | Operation | Arguments | Success results | First use |
| --- | --- | --- | --- | --- |
| 0 | `clock` | — | Current guest ns | U1 |
| 1 | `sleep_until` | Deadline | — | U1 |
| 2 | `exit` | Exit code | Does not return | U1 |
| 3 | `tick` | — | — | U1 test image |
| 4 | `probe_result` | Observed status, validation result, lookup outcome | — | R1 test image |
| 16 | `call` | Endpoint, request address, length, reply address, deadline, trace tag | Reply length, optional grant | I1 |
| 17 | `receive` | Endpoint, destination, deadline | Request length, reply right | I1 |
| 18 | `reply` | Reply right, source, length, optional grant | — | I1 |
| 19 | `close` | Handle | — | I1 |

`sleep_until` succeeds immediately for a past deadline. Only Heartbeat can
emit a tick. The kernel supplies its identity and timestamp. A trace tag
is diagnostic metadata and must be zero outside the test image.

Only the test Probe can submit a [client report](recovery.md#calls-and-grants).
Use a defined status below. Encode validation as 0 (no payload on error),
1 (matched) or 2 (mismatched). For lookup replies encode 1 (available),
2 (unavailable) or 3 (denied). Use 0 for other calls and IPC errors.
Probe validates the decoded reply and presence or absence of a grant.
The host verifies target identity against kernel grant and delivery events.

Bind the report to the most recent unreported `call` return on that thread.
Record the kernel status, attempt and call identities when applicable,
and observed fields separately. Return `Denied` for the wrong role and
`InvalidArgument` for unknown codes, duplicates or no pending return.
Preserve a valid report that disagrees with the kernel as evidence of
failure. A new call retires the preceding reporting opportunity. A report
cannot affect a call or grant. Omit both reporting operations outside tests.

## Buffer and handle contract

- Each receive and reply destination must hold 64 writable bytes. Copy only
  the returned length. Source length is 0–64 bytes. Ignore the source address
  for zero length. Keep source and destination ranges disjoint, including
  backing bytes. For the initial private-memory design, allow only one
  user mapping of each private frame. Check the full 64-byte destination
  capacity even if the reply later uses fewer bytes.
- Before queueing, check length, arithmetic overflow, user bounds and every
  page's effective permissions. Snapshot request bytes. Keep the reply
  destination mapped until completion or cancellation. Keep a blocked
  receive destination stable until delivery or cancellation as well.
  A rejected range must leave every destination byte unchanged.
  The [fixed I1 fixtures](architecture.md#ipc-resource-accounting) track
  pins for the full capacity through the owning call or receive slot.
- Handle zero means no grant. All other handles are process-local and opaque.
  A lookup grant installs a fresh call-only handle in the caller. The
  supervisor retains its own authority. Echo must pass zero for a grant.
- Use page-by-page copies tied to the owning address space. Verify every
  page before the first write. Keep mappings stable until the copy finishes.
  Never construct one Rust slice over unrelated frames. An unexpected
  fault during a supposedly safe copy fails the trial. The
  [cancellation test](memory-safety.md#a-cancellation-that-could-corrupt-the-next-process)
  covers a late reply after the destination changes owner.
- In this draft `close` releases a persistent call handle. Reject attempts
  to close receive or one-use reply rights with `Denied`. Terminal call
  transitions or process teardown reclaim those rights. Require finite
  deadlines for calls in all scenarios.

## Restart fixture operations

These assignments apply to [R1-REUSE](recovery.md#restart-fixture) and
[R1-PROGRESS](recovery.md#progress-during-replacement).
The argument is in `rdi`, the status in `rax` and the first result in
`rcx`. The kernel checks the calling role independently of argument values.
The fixed lookup has one caller and one target. There is no name parser.

| ID | Caller | Operation | Successful handoff |
| --- | --- | --- | --- |
| 32 | Supervisor | Launch template 1 Heartbeat, 2 Echo or 3 Probe | Run the staged child. Echo launch returns its generation after readiness |
| 33 | Echo | Signal the launch generation | Resume the supervisor. Reject a duplicate or stale signal |
| 34 | Supervisor | Publish a ready generation | Enable the private binding route |
| 35 | Supervisor | Reap the reported dead generation | Clear inactive stacks. R1-REUSE then dispatches Heartbeat |
| 36 | Probe | Request a binding | Block for a fresh local call handle or zero for unavailable in R1-PROGRESS |
| 37 | Supervisor | Bind a pending lookup to a published generation | Run Probe and return the dead generation to the supervisor on fault |
| 38 | Supervisor | Wait until the absolute restart deadline | In R1-PROGRESS, refuse a pending lookup and return 1 on retry or 0 at expiry |
| 39 | Supervisor | Wait for lookup after publication | In R1-PROGRESS, resume immediately if pending or after Probe’s retry |

R1-PROGRESS returns the fault time in `r11` on operation 37. It adds
Probe clock, absolute sleep, successful exit and workload reports on
operations 0, 1, 2 and 4. The adapter checks the expected status and
validation tuple for each request tag in `r9`. The host verifies report
order against deliveries and completions. General report binding and
lookup reports remain part of the draft. Heartbeat reserves `r15` for
the timer release flag in this fixture.

Echo starts with its receive handle in `rdi` and generation in `rsi`.
The other roles start with zero argument registers. Launch authority is
fixed by the supervisor role and template number. The supervisor cannot
choose addresses, change permissions or use a client endpoint.
These direct handoffs are specific to the fixed schedule.

## Reply outcomes

Validate the live right and resolve expiry under the [call lifetime rules](architecture.md#call-lifetime)
before changing a destination. A successful reply commits the bytes, any
permitted grant and the terminal status together. On error, leave destination
bytes and grant slots unchanged.

| Condition | Operation result | Effect on the call |
| --- | --- | --- |
| No slot for a reply right at receive | Receiver gets `NoSpace` | Leave the request queued under its original deadline |
| Invalid length, unreadable source or forbidden grant on a live reply | Replier gets the matching validation error | Keep the right live for a corrected reply until termination |
| Valid lookup reply but caller has no free grant slot | Replier and caller get `NoSpace` | Consume the reply right and complete once |
| Requested Echo died before the lookup grant committed | Supervisor gets `StaleHandle` for the grant source | Keep the live lookup reply right for an unavailable response without a grant |
| Reply follows timeout, caller exit, endpoint death or successful reply | Replier gets `StaleHandle` for the reply right | No second completion or grant |

The two `StaleHandle` cases refer to different objects. The supervisor
may retry a failed grant as a grant-free reply on the same lookup right.
If that right is already stale, stop. Never retry the original service call.

## Status codes

| Value | Name | Meaning |
| --- | --- | --- |
| 0 | `Ok` | Operation succeeded |
| 1 | `UnknownOp` | Unassigned operation |
| 2 | `InvalidArgument` | Bad length, overlapping buffers or invalid option |
| 3 | `BadAddress` | Overflow or inaccessible user range |
| 4 | `Denied` | Missing authority or wrong object type |
| 5 | `StaleHandle` | Absent, revoked or consumed handle |
| 6 | `Busy` | Endpoint queue full |
| 7 | `TimedOut` | Deadline reached |
| 8 | `PeerDied` | Endpoint died during an accepted call |
| 9 | `NoSpace` | Required handle slot unavailable |

A lookup service reply distinguishes `available`, `unavailable` and
`denied`. Only `available` carries a nonzero grant. The latter two are
successful IPC with no grant. A kernel refusal to install unauthorized
rights is a syscall error. Specify the service encoding in `protocol`.

## Acceptance and open decisions

The `u1-unknown` guest passes an all-ones operation number and checks
all six argument registers on return. In `u1-clock`, Probe requires two
increasing nanosecond values in `rcx` with zero status and zero `r11`.
The `u1-return` guest enters with RSP at `0x7ffef000`. The kernel must
reject that return before `iretq` and resume Heartbeat.
I1 must test exact lengths 0, 64 and 65, a
cross-page rejection and the I1 [race cases](architecture.md#call-lifetime).
The I1 fixtures cover blocking receive and timer-driven wakeups.
R1-REUSE exercises one private lookup route. The general management ABI
still needs endpoint administration and a way to stop a starting child.
Provide one bounded wait across lookup endpoints, reserved child events
and an absolute deadline. Check pending events and enter the wait
atomically. Process deaths before lookups. Test a death just before the
wait and a lookup while a restart timer is armed. Reuse the [waiter
tests](architecture.md#a-waiter-must-see-the-event) to check that no
event needs a second notification.

Require a launch handle and reject caller-supplied image addresses, rights
outside the template and cross-role grants. Follow the [supervisor limits](security-architecture.md#limit-the-supervisor).
