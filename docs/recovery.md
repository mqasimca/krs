# Recovery experiment

[Architecture](architecture.md) · [R1 and E1](roadmap.md)

**Protocol draft. No paired measurements yet.** The experiment asks whether a fresh
Echo instance can answer a new request after a crash while Heartbeat continues
to make progress. It cannot establish recovery of persistent state.

## Restart fixture

Run `python3 -B tools/b1/run.py r1-restart --verify tools/b1/reviewed.json`
for R1-REUSE. This functional test has no control arm or timing verdict.
It uses four static Ring 3 executables and a 112-frame arena. The kernel
validates and stages the images before entry. Only the
[supervisor](../kernel/src/user/supervisor.S) starts runnable. It selects
the Heartbeat, Echo and Probe templates through [management calls](syscall-abi.md#restart-fixture-operations).
The [adapter](../kernel/src/arch/x86_64/users/restart.rs) authenticates
each task by CR3 and its kernel stack. The fourth address-space slot is
reserved for the supervisor in this image. It has no client IPC rights.

1. Heartbeat initializes private memory and ticks. Echo signals readiness
   within 100 guest ms. A duplicate signal must fail. The supervisor
   publishes the live generation. Probe cannot launch children. Its
   private lookup blocks until the supervisor installs a call-only grant.
2. [Echo](../kernel/src/user/restart_echo.S) accepts request 11, marks its
   stack and executes `ud2` at `0x400200`. Only this user fault with the
   expected frame qualifies. The kernel revokes the endpoint and records
   the dead generation for the supervisor. [Probe](../kernel/src/user/restart_probe.S)
   checks one `PeerDied` result, an untouched buffer and a stale handle.
   Its second lookup transfers execution to the waiting supervisor.
3. The supervisor reaps the stopped instance. The kernel requires zero
   live IPC resources and clears Echo’s 64 KiB user stack and 16 KiB
   kernel stack. The same Heartbeat ticks before the supervisor selects
   the Echo template again. The kernel rebuilds the register frame using
   the validated entry and a new endpoint grant. The replacement checks
   both old stack locations are zero before signalling readiness.
4. After publication and a fresh binding, Probe verifies the old handle
   is still stale, sends request 12, checks the returned bytes and closes
   the fresh handle. The kernel checks IPC cleanup. Heartbeat verifies
   its stack and private word again before tick three. The runner requires
   the exact ordered markers, QMP shutdown and exit 33.

The immutable text, page tables and physical allocation stay reserved
for the same template. The fixture reuses those mappings and resets the
writable state in place. It does not exercise dynamic allocation, general
event routing or independent timer scheduling. Readiness time is checked
at the signal. A missing signal relies on the host watchdog. The
[host tests](../kernel/tests/restart.rs) separately cover early death,
the exact readiness deadline, stale publication and exhausted budget.

## Lifecycle

| Current state | Event | Supervisor action | Next state |
| --- | --- | --- | --- |
| Starting | Valid readiness and successful publication | Make the live binding available | Running |
| Running | Kernel reports death | Remove the binding and reap the child | Stopped |
| Stopped | Restart available | Consume budget and launch a fresh generation | Starting |
| Stopped | Budget exhausted | Keep lookup unavailable and record failure | Failed |
| Starting | Launch failure, death before publication or readiness timeout | Revoke provisional rights, stop any live instance, unwind and record failure | Failed |

Allow one restart per trial. Spend it on the replacement attempt, even
if that launch fails. On death the kernel immediately disables the old
endpoint and all derived rights before notifying the supervisor. Prevent
further execution of the dead child. Reclaim in bounded steps. Finish
reaping before allocating the replacement.

Start the 100 guest ms readiness deadline when the new thread becomes
runnable. The kernel records the time it accepts the one-use signal.
Require the current live instance and a signal strictly before the deadline.
A signal at the deadline loses. Delayed supervisor dispatch does not erase
an on-time signal. Reject stale and duplicate signals without changing state.

Only Running can return a binding. The supervisor decides when to publish.
The kernel rechecks liveness and accepted readiness when enabling delegation
for that instance. Record `published` at that transition. Death before this
point fails startup. Death after it invalidates the binding immediately,
even if the supervisor has yet to process the fault. Check the [lookup
races](architecture.md#call-lifetime) at grant commit.

On death, complete each unexpired pending call with `PeerDied`.
Reject subsequent use of its handles with `StaleHandle`. A deadline that
wins the race completes the call with `TimedOut`. Each call gets one terminal
outcome under the [call lifetime rules](architecture.md#call-lifetime).
Never replay a request automatically. An interrupted operation
may already have changed external state.

## Live service timeout

Use a separate negative test. After readiness, Echo receives a call and
spins without replying. Set a finite call deadline and keep Heartbeat
active. Require a single `TimedOut`, invalidation of the reply right and
at least one later tick. Observe for another ten requested tick periods.
Require the original generation to remain alive with no restart or replay.
End this VM explicitly. This validates deadline enforcement. A service can
still be unavailable, so exclude this case from recovery statistics.

## Progress during replacement

Run `python3 -B tools/b1/run.py r1-progress --verify tools/b1/reviewed.json`.
The test uses the same four templates as R1-REUSE with a
[workload Probe](../kernel/src/user/progress_probe.S). It checks requests
1–10, the request-11 crash, one replacement, reply 12, diagnostic 90,
the rejected close and both 330 ms observation windows. The supervisor
adds 50 ms to the kernel fault timestamp. It answers pending lookups as
unavailable while waiting. Probe sleeps for at least 1 ms before retrying.
A lookup arriving as the deadline expires can remain pending for publication.

The [scheduler](../kernel/src/progress.rs) advances Heartbeat deadlines
from the first tick and skips missed releases. While Probe sleeps, the
[adapter](../kernel/src/arch/x86_64/users/progress.rs) arms local APIC
one-shots in the Heartbeat task’s Ring 3 pause loop. Each interrupt
compares HPET time to the three absolute deadlines. It can release a tick,
wake Probe or resume the supervisor independently of how many ticks were
observed. Only Heartbeat’s authenticated syscall records a tick. Its
counter, private memory and stack survive both launches. Other tasks run
to the next handoff. This test does not establish general preemption.

The [recorder](../kernel/src/arch/x86_64/users/progress/trace.rs) holds
128 ticks and 256 lifecycle records separately until normal Probe exit.
Overflow fails the guest. Each serial row has four hex digits of sequence,
16 of HPET nanoseconds, 16 of event value and a kernel-selected label.
The [host validator](../tools/b1/progress.py) merges by sequence, verifies
the order, generations and timing, and checks both edges of the continuity
interval. The runner allows 24 KiB of serial data for this variant and
4 KiB for the others. Inspect `progress` in the run’s `summary.json` for
tick counts, unavailable responses and nanosecond intervals.

This is a separate fault-only image. The two resource checks require
an active binding, no pending lookup, empty IPC state and 16 free frames
in the fixed arena. Per-owner resource traces, kernel-assigned call IDs,
the guest run-ID handoff and randomized control pairs remain planned.
The following criteria also apply to the eventual paired-image version.

A fast restart can fit between two scheduled ticks. Run `R1-PROGRESS`
separately to make the question observable. In the supervisor, delay
replacement launch until at least 50 guest ms after the recorded fault.
Use an absolute timer, independent of tick observations. Keep Heartbeat
on its 10 ms schedule. Start the new instance's readiness deadline only
when it becomes runnable. Use the supervisor's bounded event wait so
lookups remain serviceable during the delay. Run the fault workload below
with the same deadlines and evidence requirements.

Require the same Heartbeat instance to issue a tick strictly between
the fault and replacement launch, plus a valid earlier tick and a tick
after reply 12. Enforce the same 30 ms gap limit and require recovery.
Fail a complete trace with no in-window tick. Report this as evidence
during an intentionally extended outage. Exclude it from timing pairs.

## Paired trial

Use the same test image, one virtual CPU and a fresh VM for each arm.
Before launch, shuffle 15 control-first and 15 fault-first pairs using
the host OS random source. Save the complete order. Assign each arm a
unique run ID and both arms one pair ID. Run each pair consecutively.
Retain actual order and every attempt. Record retries separately. Never
replace a failed observation with a retry.

The host supplies two [test inputs](#binding-a-trace-to-an-attempt)
outside the image. Only the one-byte arm selector (0 control, 1 fault)
reaches Echo's immutable startup data. It changes only whether Echo
faults on request 11. The run ID labels the trace. No plugin gets device
access or a new handle. Keep firmware, image, limits, workload, trace
settings and clock configuration identical. Freeze the sample count and
limits before measurement.

1. Give Probe its original Echo handle through lookup. Require ten
   successful calls and their client reports. Heartbeat uses absolute
   10 guest ms deadlines, skips missed periods and never sends catch-up
   bursts. After reporting 10, Probe reads `clock` and uses `sleep_until`
   for a fixed 330 guest ms. It has no right to observe Heartbeat.
2. Send request 11. In the control arm Echo replies normally. In the fault
   arm the test build of Echo executes an invalid instruction after receipt
   and before replying. Use the [reviewed test entry point](memory-safety.md#fault-tests-must-have-defined-behavior).
   Record delivery, the exception and the terminal result. Use the same
   finite IPC deadlines in both arms. A timeout on request 11 fails the
   trial even if a new instance later answers.
3. Retain the original handle value. Resolve Echo again. After each
   `unavailable` report, wait at least one guest millisecond before the
   next lookup. Cap this phase at 501 lookups including the first. Stop
   and fail if the final lookup still has no grant. Stop earlier on an
   error. Probe applies its own finite deadlines. Only the host scores
   the full interval from delivery. Send request 12 through the
   new grant. Require the correct payload and the expected instance
   (original in control, fresh in fault). From delivery of 11 to the kernel
   timestamp of the matched `probe_result` for 12 allow at most 500 guest
   ms. Include any scheduling delay after validation. After reporting 12,
   Probe waits another 330 guest ms using its own clock.
4. After this wait, use the original handle exactly once for diagnostic
   request 90. Require a valid reply in control and `StaleHandle` in fault,
   confirmed by Probe in both arms. Exclude 90 from workload counts. Close
   the original handle. Expect `Ok` in control and `StaleHandle` in fault.
   Budget for two simultaneous Echo handles in control.
5. Probe requests normal exit. The paired test adapter freezes the run
   before Probe teardown and drains the [recording](#recording-without-blocking-the-workload).
   Early exit cannot satisfy the host's independent checks. Apply a 30 s
   host deadline starting before launch, including setup and export.
   Follow the [boot verdicts](boot.md#boot-verdicts) through shutdown.
   Retain every attempt, including setup failures.

### Observation windows

Only the host counts ticks. Require at least ten authenticated ticks from
the same Heartbeat **after report 10 and before attempt 11**, and ten more
**after report 12 and before attempt 90**. Require at least 330 ms elapsed
in each window. The proposed wait is eleven times the 30 ms maximum gap.
It leaves room for ten ticks strictly inside each interval without adding
a channel between the services. Keep both waits outside the measured
interruption. Neither sleeping nor a timer interrupt counts as progress.

Check continuity from Probe becoming runnable through the start of attempt
90. Include the leading interval before the first tick, every adjacent
gap and the trailing interval after the last tick. For example, a 40 ms
silence after the last tick fails even if all adjacent gaps are 10 ms.
Use guest timestamps for durations and sequence for ordering equal times.
Keep the [strict progress test](#progress-during-replacement) separate.

The kernel test adapter takes resource snapshots at two existing boundaries.
Take the first **before** validating attempt 11, with one original Echo
handle, and the second at Probe's normal exit entry **before** releasing
its objects, with just the new Echo handle. Require zero active calls at
both points. Record the close attempt and result even for a stale handle.
Match the checkpoints and their order to the complete client trace. A
claimed request tag alone cannot establish the phase or grant authority.

## Binding a trace to an attempt

Before launch the runner reserves a fresh ID and saves it with the expected
scenario, variant, image digest and, for a pair, pair ID and selected arm.
For each guest that emits the structured trace, pass the run ID as a
separate [QEMU firmware item](https://www.qemu.org/docs/master/specs/fw_cfg.html).
B1 uses its private VM capture without this structured header.

- Propose `opt/krs/run-id` with 1–64 ASCII letters, digits, underscores or
  hyphens and no terminator. For paired runs also use `opt/krs/arm` with
  exactly one binary byte. Reject any value other than 0 or 1. The delayed
  progress case uses the fault arm.
  Keep the host's pair ID in the plan. The run ID never selects behavior.
- The test adapter uses programmed I/O before user entry. Check the device
  signature. Bound the directory count and total size, decode the big-endian
  count, sizes and selectors and check terminated names. Require exactly
  one entry per expected item and reject an ambiguous selector. Read the
  bounded values once. Do not use DMA or lengths supplied by plugins.
- The kernel records the ID and applicable arm in the trace header. Compare
  them with the host's independent record before associating trace events
  with the attempt. Reject missing, malformed or duplicate inputs before workload
  entry. A contradictory header fails the trial. A lost header alone leaves
  it incomplete. Keep independent VM failures such as a reset even if the
  trace is unusable. Never join events across attempts.
- In offline fixtures substitute a previous run's valid header, swap the
  two arms and truncate the directory. Test ID lengths 0, 1, 64 and 65.
  Require a fresh ID on retry. Identity correlation assumes a trusted
  test kernel and collector. The ID cannot authenticate a malicious guest.

## Trace contract

Use the [host result contract](agent-debugging.md#result-contract) for
per-attempt summaries. For diagnostic and measurement IPC, include a kernel-assigned
`call_id` on accepted calls, their delivery and terminal transitions.
Never reuse an ID within an attempt. For a rejected reply record the
attempted reply operation and status separately from call completion.
Correlate with a test-local right identifier when available. A stale right
may no longer resolve to a live call. Never invent a matching call ID.

Use a monotonic guest counter that advances independently of scheduler
interrupt delivery. Record its source, frequency, resolution, conversion
and wrap handling. In U1, delay a timer interrupt and require elapsed
time to include the delay. Test counter wrap and checked conversion with
host fixtures. Use the same clock for deadlines and guest events. The host
clock bounds runner time only.

Use independent bounded buffers for Heartbeat and lifecycle events.
Merge by sequence number after capture. Report any overflow.

Emit a tick only when Heartbeat executes a reporting syscall. A timer
interrupt alone cannot establish userspace progress. Give each attempt a
unique run ID. Use one sequence counter shared by all buffers, starting
at 1. Include the run ID and schema in the stream header. Require a final
record with the last data sequence, per-buffer event counts and overflow
counts. Check every sequence through the declared last event. Counter
wrap, duplicate sequences, backwards timestamps, mixed runs and explicit
overflow fail the trial. A gap with no evidence of its cause leaves the
trace incomplete unless a violation is already established.

Each event records `seq`, `guest_ns`, `event`, `service` and `generation`.
Sequence breaks timestamp ties. Use opaque labels local to one run for
processes, endpoints and handle installations. A stale target can be
unknown. Leave the identity null when there is no live target.

### Recording without blocking the workload

During a measured run, emit the header before starting the workload.
Record events in preallocated kernel memory. Never wait for serial output,
allocate a new buffer or sample away required transitions in the timed
path. For one CPU, serialize timestamp, sequence assignment, bounded
record write and commit against ordinary interrupt writers. Fault and
emergency paths cannot wait for a lock held by interrupted code. Expose
only committed records. A reserved slot is not proof an event occurred.

Size each buffer from the frozen workload, including rejected operations,
polls and reports. With a 500 ms window and at least 1 ms between lookups,
there can be at most 501 starts, counting both endpoints. Even four records
per completed lookup (accept, deliver, complete and client report) would
require 2,004 records for 501 polls. Add attempts, grants, ticks, startup,
cleanup and error paths separately. Use this arithmetic to check a proposed
capacity against the rest of the workload. Count bytes as well as events.
Document a hard cap even for a stalled or malformed workload.

On exhaustion preserve committed records, set a separately reserved
overflow indicator and stop the test. A reported overflow fails. Freeze
all writers before collecting the final counts and draining the records
to serial. Observe the host deadline through export and guest exit.
Never discard early events to make the suffix look complete.

| Failure fixture | Interpretation |
| --- | --- |
| Interrupt a writer after reservation, before commit | Do not decode the slot. An interrupted capture cannot pass |
| Exactly fill a buffer, then require one more event | The exact fit retains all events. The extra event signals overflow without overwriting evidence |
| Stall serial export after the last guest event | Apply the [boot deadline and capture rules](boot.md#boot-verdicts). Never infer a slow restart from a blocked export |
| Reset before the drain | The reset fails the trial even if only the header survives. The last internal transition is unknown |

A diagnostic rerun may stream bounded checkpoints during execution to
locate a hang. Record the different observation mode and its costs. Exclude
such runs from timing pairs. They cannot reconstruct an event lost from
the original VM. See [trace research](research.md#trace-capture).

### Calls and grants

1. Give each attempted call an `attempt_id` before validation. Record
   caller, operation class (lookup or Echo), diagnostic `request_id` and
   source `handle_id` when known. Keep a bounded test-only history mapping
   the original caller and full handle value to its installation label
   through the stale check. Never export raw handles. Neither that history
   nor the client-supplied tag confers authority.
2. Record exactly one `call_end` with status for each accepted `call_id`.
   A rejected attempt gets `call_reject` and a status without a `call_id`.
   Include `attempt_id` on both paths. Keep client observations separate.
3. At lookup reply commit record either an explicit null grant or the
   installed `handle_id`, destination process, endpoint, service generation
   and rights attached to the lookup's `call_id`. Require call-only access
   to the live published Echo. `Ok` with a null grant can be ordinary
   polling. A successful lookup **with a binding** requires the grant.
   Compare with the service result decoded by Probe. The kernel never
   interprets service bytes.
4. In both arms require a [client report](syscall-abi.md#proposed-operations)
   after **every** Probe call attempt, including lookup polls and 90,
   before the next call. Bind it to the pending `attempt_id` in the
   kernel. Compare observed and kernel statuses, validation result and
   lookup outcome. For 12, match the source handle to the new lookup
   installation. For 90, match it to the original installation, even when
   the target no longer exists. A different stale handle fails this test.
5. Timestamp `probe_result` on entry to the reporting syscall. Record
   `ready`, `published`, `fault`, `launch` and `receive` from kernel events
   bound to the actual instance. Record publication before the first
   installation for that instance. Include the identity and type of the
   fault, so an arbitrary death cannot stand in for the injection.

The following abbreviated order illustrates the fault arm. Heartbeat
events can occur between any two rows.

```text
receive       echo g1  request=11 handle=h1
fault         echo g1  invalid_instruction
call_end      echo g1  request=11 PeerDied
probe_result  probe    request=11 PeerDied
launch        echo g2
ready         echo g2
published     echo g2
call_end      lookup   Ok grant=h2 target=g2
probe_result  probe    Ok available
receive       echo g2  request=12 handle=h2
call_end      echo g2  request=12 Ok
probe_result  probe    request=12 Ok matched
... at least ten more ticks in the closing window ...
call_reject   unknown  request=90 handle=h1 StaleHandle
probe_result  probe    request=90 StaleHandle
```

Require causal order, allowing other events between these rows. Probe may
run after the replacement has started. Require exactly one delivery of
request 11, before the injected fault. No automatic replay is permitted.

## Synthetic timing check

Use these invented guest millisecond timestamps for an E1 parser test.
Real traces use nanoseconds. Assume all omitted checks pass.

| Arm | Receive 11 | Fault | Publish replacement | Reply committed for 12 | Matched `probe_result` for 12 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Control | 100 | — | — | 103 | 104 |
| Fault | 100 | 101 | 109 | 111 | 113 |

| Expected measure | Guest ms |
| --- | ---: |
| Restart time | 8 |
| Observed recovery | 12 |
| Fault interruption | 13 |
| Control interruption | 4 |
| Paired difference | +9 |

Stopping at reply commit would give a paired difference of 8 ms and
miss the extra millisecond Probe spent validating and reporting in the
fault arm. Use the report timestamp in both arms.

The [documentation check](../CONTRIBUTING.md#documentation-checks) recomputes
these values. The future E1 reporter must also handle these mutations.

| Change one input | Required interpretation |
| --- | --- |
| Lose the publication record, leaving an unexplained sequence gap | Incomplete if there is no other violation. No restart duration |
| Supply a complete trace with a missing publication, client report or terminal outcome | Failed because the required transition is absent |
| Grant before publication, use the wrong endpoint, or return `available` without a grant | Failed. An earlier `unavailable` plus no grant is valid polling |
| Use a different stale handle for 90 or report `Ok` after `StaleHandle` | Failed in the fault arm |
| Report 12 at 500 ms since delivery of 11, then 1 ns later | The first meets the deadline. The second fails even if validation finished earlier |
| Replace the new generation with the original one | Failed even if the elapsed times match |
| Record a reset and truncate the tail | Failed. Retain the capture gap |
| Set a leading, interior or trailing gap to 30 ms, then add 1 ns | The first meets the limit. The second fails |
| Supply a complete trace with nine ticks in either observation window | Fail even if the wait elapsed. A capture gap without another violation is incomplete |
| Take the last resource snapshot only after Probe exits | Fail the complete trace. Teardown may already have erased a leak |
| Remove the control arm or change its firmware | Show the available observations. Exclude the pair from the difference |
| Rerun the failed arm successfully | Keep the original failure and the new attempt separate |

## Report and verdict

| Measure | Definition |
| --- | --- |
| Observed recovery | Fault to matched `probe_result` for request 12. Includes scheduling, discovery, polling, validation and reporting |
| Restart time | Guest time from the fault to publication of the new binding. Record a separate `published` event |
| Service interruption | Delivery of 11 to matched `probe_result` for 12 in each arm. Compare fault minus control |
| Workload outcomes | Count successful, failed and missing terminal outcomes across IDs 1–12. Flag duplicate completions separately |
| Heartbeat delay | Largest interval including both [window edges](#observation-windows). Report the difference within each pair |
| Resource balance | Compare the per-owner resources below before request 11 and after closing the original handle |

Require 12 successful workload calls in control. Require 11 successes and
one `PeerDied` for request 11 in the fault arm. Check exactly one terminal
outcome per accepted call ID, then check the expected workload IDs.
Check diagnostic 90 independently. Fail on an incorrect generation,
leaked resources, missing required transitions in a complete trace,
duplicate completions or any measured gap over 30 ms. Require the
same Heartbeat instance throughout. Include the gaps crossing
the fault and the end of recovery.
Report the number of ticks strictly inside the recovery interval. With
zero ticks, report insufficient evidence of progress inside that interval,
even when the continuity and recovery criteria pass.

At both snapshots compare live children, endpoints, handle slots, queued
and delivered calls, reply rights, timers, pinned destinations, private
frames, page-table frames, kernel stacks and pending reclamation. Use
a per-role inventory for each observed wait state. A waiting Echo may
own a receive destination and timer. An Echo between reply and receive
must own neither for that receive. Account separately for Heartbeat's
sleep and the supervisor's event wait. Verify each live pin or timer
against the exact current wait and generation. Exercise a leaked timer
alongside a legitimate one. Equal totals alone cannot prove balance.
Require no references to the dead instance. Exclude retained diagnostic
records from live objects, but bound their storage. Inject one leaked
resource of each class in offline fixtures.

Record every launch attempt. Apply [boot verdict precedence](boot.md#boot-verdicts).
Confirmed violations fail even with a truncated trace. Otherwise a gap or
missing final record is incomplete. Only a complete capture can establish
that a required event never occurred. Verify attempts equal passed plus
failed plus incomplete.

Give the median and maximum for available durations with their sample
counts. Never substitute zero for a missing duration. Keep
unpaired observations visible and exclude them from paired differences.

Compute the primary paired difference only when both arms pass and their
required inputs match. Check the two distinct run IDs and opposite arm
values against the saved plan before comparing the common inputs. Show
excluded pairs and reasons, then break the paired differences down by
which arm ran first. Report how many attempts
reached each milestone and which durations are missing. Thirty pairs
support a descriptive comparison on the recorded setup. They cannot
establish a worst-case latency or a population reliability guarantee.
