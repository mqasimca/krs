# Roadmap and acceptance tests

[Overview](../README.md) · [Planned files](layout.md) · [Agent guide](../AGENTS.md)

This table owns milestone status. Each row depends on the previous row.
The B1 kernel boots under the [local QEMU profile](boot.md#local-boot-checks).
U1 runs two fixed user executables in QEMU. The [Ring 3 fixtures](architecture.md#ring-3-fixtures)
check page faults, timer preemption, restricted instructions, port I/O,
unknown operations, live permission changes, the guest clock, invalid
stack returns and launch rollback. Recoverable runs check reclamation.
Terminal runs require an identified emergency stack. I1 adds a third
user root for [Echo](architecture.md#echo-fixture).

| ID | Status | Deliverable | Evidence required to close |
| --- | --- | --- | --- |
| D0 | In review | Design and experimental scope | Review isolation, build authority, ownership, recovery and the proposed Linux comparison |
| B1 | Verified locally | Repeatable boot | Serial transcript and negative boot tests |
| U1 | In progress | Isolated user processes | A faulting Probe and a continuing Heartbeat |
| I1 | In progress | Bounded communication | Echo round trip and rejected invalid operations |
| R1 | In progress | Supervised restart | Matched control and fault traces |
| E1 | Planned | Reproducible report | Raw evidence, replayable analysis and failure totals |

For U1, I1 and R1 include all matching IDs from the
[threat matrix](threat-model.md#review-matrix) in the acceptance evidence.

For each guest milestone follow the [execution sequence](security-architecture.md#execution-sequence)
up to its supported launch stage. Include the [memory safety evidence](memory-safety.md#review-evidence)
for the affected modules. Keep security tests separate from timing runs.

The [diagnostic guide](agent-debugging.md) maps scenario IDs to likely files.
IDs identify requirements across runs. Use a new run ID for every attempt.

## B1

**B1-MAP** covers the [handoff and map fixtures](boot.md#handoff-to-the-kernel).
The [host tests](../kernel/tests/memory_map.rs) cover interval validation
and reservation. The [numeric handoff tests](../kernel/tests/boot_handoff.rs)
cover revision fields, response spans, table capacity, descriptor addresses
and direct map arithmetic. The guest adapter now reads real responses
and validates copied descriptors before reporting success. See the [build commands](../AGENTS.md#checks-available-now).

**B1-BOOT** covers the normal boot and panic, reset and hang variants.
Deliver the first [host results](agent-debugging.md#result-contract) here.
Require the normal boot to succeed and each deliberate fault to be
identified correctly. Test a marker followed by a reset. Save the
attempt even if QEMU exits before producing serial output. Include a
failure [before the exception path works](boot.md#before-exception-handling-is-available).
Verify the [selected image](image-trust.md#local-research-builds) independently
and record which artifacts reproduce on a second clean build.

**Boot and observe.** The [local runner](boot.md#local-boot-checks)
exercises all five variants. The [isolated rebuilds](boot.md#reproduce-reviewed-b1-images)
matched the reviewed disk and ELF hashes for each variant. The
[stack bound](memory-safety.md#b1-stack-review) applies only to those ELFs.

Use the [boot contract](boot.md) for launch, completion and classification.
Require one marker, the expected guest exit and uninterrupted monitor
capture for normal boot. Test the [offline fixtures](boot.md#boot-verdicts)
first. Reuse the same lifecycle checks for every guest milestone.

## U1

The [U1-LOAD tests](../kernel/tests/user_image.rs) cover the
[initial image profile](security-architecture.md#u1-image-profile) on
the host. Run `cargo test --locked --test user_image`. The validator
checks both images before allocating user frames. Guest launch supports
one RX segment per image. In `u1-rollback` staging exhausts the arena
after mapping pages for both roles. The kernel checks both roots are
gone and all 64 frames are free before retrying on the same arena.

The [memory probe](architecture.md#private-frame-and-page-table-probe)
covers frame separation, zeroing and remapping under real CR3 switches.
The [host fixtures](../kernel/tests/address_spaces.rs) inspect table bytes,
rejection and reclamation. U1-MEM now includes a user-mode foreign read.
U1-PAGING tests a live downgrade separately from sealed text. U1-STATE
checks clean general registers, vector traps and denied port reads.
U1-ABI checks unknown operations, preserved arguments, monotonic clock
readings and a user stack pointer in the guard page. The
[lifecycle tests](../kernel/tests/lifecycle.rs) cover clock rollover,
invalid return attribution, staging rollback and failed cleanup.

**Exception evidence.** The [stack fixtures](architecture.md#ring-3-fixtures)
take a syscall and local APIC interrupt on each task's kernel stack.
A user guard fault stops Probe. A kernel guard fault ends the VM on
IST3. A controlled software interrupt tests IST1 separately. The IST1
test does not induce a hardware double fault. General scheduling,
`sleep_until`, `exit` and broader privilege tests remain open.

## I1

**Implemented subset.** The `i1-echo` QEMU guest runs one Probe, Echo
and Heartbeat. It exercises I1-COPY and successful and rejected calls.
The [race fixtures](architecture.md#echo-fixture)
exercise two isolated clients, saturation, blocked receive, timer-driven
cancellation, stale replies and Echo death. The [host tests](../kernel/tests/ipc.rs)
also exercise slot exhaustion and caller exit. The [wait model](../kernel/tests/wait_model.rs)
checks 7,560 schedules twice, on fresh and reused identities.
[Resource checks](architecture.md#ipc-resource-accounting) cover physical
pin ownership, terminal cleanup and frame reassignment. The I1 fixtures
use fixed single-CPU schedules. Live service replacement and lookup grants
remain R1 work.

**Acceptance criteria.** Give Probe a call handle at launch.
Exercise empty and maximum-size payloads, an oversized message, an invalid
reply buffer spanning a writable page and a read-only page,
wrong rights, a full queue, a timeout and a second use of a
consumed reply right. A rejected copy must leave both pages unchanged.
Check that rejected calls leave Echo usable. For saturation, set the queue
depth to one, pause Echo before receive, queue one client and require
`Busy` for a second. Resume Echo and drain the queue.

Use two isolated copies of Probe with distinct kernel identities in the
I1 concurrency fixtures only. Grant each one call handle. A single blocked
thread cannot submit the second request. For the death case, deliver one
request to Echo, hold the reply, then enqueue the other before the fault.
Keep Heartbeat independent. Run the [IPC race cases](architecture.md#call-lifetime)
and [slot failures](syscall-abi.md#reply-outcomes) separately. Exercise the
lookup-specific cases at R1. Test caller exit with host state transitions
as specified in the call lifetime rules. Explore [wait registration](architecture.md#a-waiter-must-see-the-event)
and timer orderings on the host. Keep a failing schedule for the deliberately
broken model.

## R1

**Implemented subset.** The [restart fixture](recovery.md#restart-fixture)
exercises R1-REUSE with a Ring 3 supervisor and three fixed templates.
The [host tests](../kernel/tests/restart.rs) cover generation checks,
readiness boundaries, publication, authority and the restart ceiling.
The [timed progress fixture](recovery.md#progress-during-replacement)
adds absolute deadlines, unavailable lookup replies and host verification
of tick windows. Paired trials, the manifest loader, a general event wait,
full trace attribution and the live timeout test remain open.

**R1-PAIR** covers matched control and fault runs. Retain separate attempt
IDs and one pair ID. Test the agent workflow by locating a bad generation
from a synthetic summary without loading the full serial log. Check both
[observation windows](recovery.md#observation-windows) and require the
second resource snapshot before Probe teardown. Reject an early exit.

**R1-PROGRESS** holds replacement for a fixed interval in a separate
[progress test](recovery.md#progress-during-replacement). Require observable
work during this interval. Exclude it from the timing sample.

**Move launch policy into the supervisor.** Extend the fixed supervisor
fixture to use approved image records. Define the remaining management calls
and the [manifest handoff](plugin-manifest.md#handoff-and-tests) first. Run the [recovery experiment](recovery.md).
Check stale handles, outstanding calls, duplicate readiness, repeated faults
and resource reclamation. Attempt lookup from an unauthorized process
using the same name as Probe. Require denial without installing a handle.
Force a second crash after restart and verify that lookup stays unavailable.
Compare actual grants and mappings with an independently reviewed fixture
at each [lifecycle checkpoint](security-architecture.md#evidence-before-making-security-claims).
Run the [interference cases](security-architecture.md#bound-interference)
and the [live timeout case](recovery.md#live-service-timeout).
Preserve both successful and failed traces. The only injection in the
paired image is the reviewed request-11 fault, selected by the arm input.
Keep other fault hooks and negative-test permissions out of that image.

## E1

**E1-REPORT** covers offline interpretation. Verify that human and JSON
output agree. Compare a captured failure with a fresh run and flag any
different inputs before attributing a change to the patch.

**Publishable evidence.** Replay stored synthetic traces in host tests.
Include missing events, duplicated replies, a guest reset and a recovery
timeout. Recompute the same counts from the same input. Record observed
numbers only after the planned paired runs and include all failed trials.
Check [timing arithmetic and exclusions](recovery.md#synthetic-timing-check)
with a missing arm, mismatched inputs and a retry as distinct cases.
Exercise the [capture failures](recovery.md#recording-without-blocking-the-workload)
including an interrupted record, overflow and a reset before export.

## Questions to resolve before expanding scope

- **Before closing I1** — Verify two-client scheduling, waiter registration
  and timer-driven cancellation against the host lifetime tests.
- **Before R1** — Freeze the management calls, launch record format,
  readiness and publication interface, resource ceilings and trace fields.
- **Before measurement** — Freeze the schedule, thresholds and trace
  capacities after separate pilot runs. Record any later change as a new
  experiment configuration. Verify both arm selectors and test a missing
  selector, a third value and a [mismatched run ID](recovery.md#binding-a-trace-to-an-attempt).
- **After E1** — Prioritize the [read-only diagnostic worker](agent-security.md#first-guest-workload-to-investigate)
  and a tuned Linux reference for the [10× target](performance.md).
  First measure Linux with both placements of the scan. Identify which
  costs must disappear and whether the remaining work fits the budget.
  Compare one change at a time before freezing the scored configurations.
  Keep the existing recovery study intact. Plan [hosted trials](cloud.md#reuse-the-local-experiment-first),
  [durable state](storage.md#when-to-revisit-guest-storage), other CPU
  architectures and multicore execution separately.
