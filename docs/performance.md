# Ten times faster than Linux

[Roadmap](roadmap.md) · [Agent workload](agent-security.md#first-guest-workload-to-investigate) · [Recovery experiment](recovery.md)

**Research target.** Aim for 10× on complete, isolated agent
operations against the fastest qualifying Linux configuration. KRS has
no runnable benchmark yet. A speedup belongs to a named workload, machine,
security profile and load. Claim 10× across the suite only if **all four**
measures below pass. Publish misses alongside wins.

## What would be fast enough?

| Test | What the client measures | Threshold for one pair |
| --- | --- | --- |
| Fresh task | From submitting a case to a verified answer and confirmation that the new worker's grants, memory and other resources have been reclaimed | Median latency below one tenth of the Linux value |
| Warm task | From sending another case to a resident worker to a verified answer and retirement of that request's grant | Median latency below one tenth of the Linux value |
| Recovery | From submitting faulting request 11 to validating the fresh reply to request 12, including discovery and waiting | Client interval below one tenth of the Linux value |
| Sustained load | Correct warm tasks per second per allocated core at the last passing load step under the same p99 limit | KRS goodput per core exceeds 10× the first failing Linux offered rate per core |

An exact 10× tie misses the threshold. Each measure needs at least 28 of
40 pairs above it and must meet the other [decision criteria](#measurement-and-decision-rule).

These are proposals for a comparison **after E1**. Keep the [original
paired experiment](recovery.md#paired-trial) as a KRS correctness test.
It compares a fault with a control in the same OS. Its paired difference
cannot serve as a Linux baseline.

## First feasibility check

Measure where Linux spends time before designing a new primitive. For a
fixed serial workload, let `f` be the fraction of its original elapsed
time that changes and `s` the speedup of just that work. Applying
[Amdahl's law](https://homepages.math.uic.edu/~jan/mcs572/mcs572notes/lec01.html)
gives a total speedup of `1 / ((1 − f) + f / s)`, ignoring added overhead.

| Original time affected | Best possible overall gain if that part vanished | Speedup of that part needed for 10× overall |
| ---: | ---: | ---: |
| 50% | 2× | Impossible |
| 80% | 5× | Impossible |
| 90% | 10× | No finite speedup |
| 95% | 20× | 19× |

For example, a **synthetic** 100 µs Linux operation leaves KRS 10 µs in
total. If 15 µs is unchanged application work, IPC alone cannot do it.
If 5 µs is fixed, the other 95 µs must fit in 5 µs. Look for work that
can be removed entirely. Count any new cost. Do this on individual paths.
Adding stage percentiles does not produce end-to-end p99. For overlapping
work and queues, measure the full path under load.

For scale, the Linux arm of [Peng et al., table 7](https://www.usenix.org/system/files/atc25-peng-yuke.pdf)
reported 59.20 µs for the fork microbenchmark and 204.8 µs for exec.
Even the choice of these two baselines would change a tenth of the
reference time from 5.92 µs to 20.48 µs. Neither result includes the
KRS diagnostic job. Set budgets from the fastest qualifying **complete**
Linux operation on the test machine.

Keep model inference, human review, external API time and [time to fix](agent-debugging.md#measuring-time-to-a-verified-fix)
separate. A kernel result says nothing by itself about their speed.

## Fixed work and security

Use the proposed read-only case service. A protected store holds at least
two cases. The worker may read one. Give both systems the same held-out
sequence of cases and the same safe Rust decision logic. Start with 32
fixed 16-byte event records per case. Include clean cases, expired replies
and wrong generations, with reused sequence numbers across tasks. Read
all 512 bytes for each job. Verify the first broken rule and sequence,
or a clean result, against an independent answer key on every run.

Use this proposed fixture to make the work reproducible. Each record has
three little-endian 32-bit fields for sequence, expected generation and
actual generation, a little-endian 16-bit case-local call identity and
one byte each for event kind and status. These are synthetic facts from a
trusted fixture. Never infer a missing identity from real logs. Freeze
allowed values and the rule order before the pilot. Sequence numbers are
ordered within a window and may start above one. Reject malformed or
incomplete fixtures. They cannot count as clean results.

For a timeout at 41 on call A, a new call B at 42 and an accepted reply to
A at 43, the expected finding is [expired reply accepted at 43](agent-debugging.md#worked-diagnosis).
Changing the last status to `StaleHandle` clears this finding. A later
successful reply to B from the wrong generation must still be detected.
Keep task identity outside the event bytes. Never infer authority from a
sequence or call number.

Compare two placements of the same computation during the pilot.

| Placement | Data crossing the boundary | What to verify |
| --- | --- | --- |
| Worker scans records | At least eight 64-byte data replies in the current KRS ABI | Bound offsets and check case identity on every page. Allow Linux to batch the same authorized bytes |
| Case service scans records | One fixed request and one short reply with the earliest sequence for each of the two rules, or absence | Check the grant before scanning, cap work and recheck liveness at delivery. Expose no arbitrary query language or code loading |

Test the service scan first. It can reduce IPC and private data exposure
using short messages. Keep the reader in userspace. The worker still
decides which finding to return. Give it the task's selected rule set
and require the earliest matching event, with an agreed tie order. In the
worker scan it computes both candidates itself. In the service scan it
receives just those candidates. The service never runs a task-supplied
predicate. Count its CPU time and show interference with a second case.
A change from eight replies to one cannot by itself establish an eightfold speedup.
Require both systems to perform the same scan, with no cached answer.
Report each placement on both systems. Keep useful baseline optimizations
on Linux even if KRS does not yet support them. Also time the same query
without a separate worker. If the simpler design satisfies the same
authority, fault containment and lifecycle requirements, it qualifies.
Otherwise report the missing guarantees with its cost.

Repeat the pilot with larger windows and a working set exceeding the last
level cache. Vary the position of the violation and mix clean and failing
cases. Publish where the preference reverses. Keep these sensitivity tests
outside the four primary decisions. The 512-byte result applies only to
that case size and input mix.

- **Fresh** means a new isolated address space with no prior task state.
  Count dispatch, launch, initial rights, first touches, case reads,
  response, verification, teardown and replenishment of prepared resources.
  A pool may contain unused clean resources within the same memory ceiling.
  Require restoration of the starting clean capacity before acknowledging
  completion. Record the initial and final inventories, pool misses and
  deferred work. Never benchmark only the pool drain.
- **Warm** reuses a worker only inside the same trust domain. It must lose
  access to the previous case. Revoking a handle cannot erase information
  already read. Use a fresh worker across confidentiality boundaries.
- **Recovery** uses a matched stateless Echo and a live Heartbeat. The
  client must observe one peer death, one fresh answer and rejection of
  the old handle. No replay. Use the same submit and validation
  boundaries in both clients. Allow each system
  its fastest qualified discovery method. Compare polling with polling
  and events with events as separate studies.
  Keep detailed internal fault timestamps as diagnostics. The [original
  500 ms rule](recovery.md#paired-trial) still applies to KRS.
- Require separate user address spaces, bounded queues and copies, checked
  rights, finite deadlines, equivalent resource ceilings and comparable
  audit evidence. Include stale access, attempted cross-task reads, partial
  copies, overload and cancellation tests before timing. No pass with a
  wrong answer, leaked resource, missed isolation check or starved witness.

## Linux must be competitive

Start with the same x86_64 host, a pinned QEMU/KVM setup and one vCPU per
guest. Boot a minimal maintained Linux guest and KRS separately. Use the
same CPU model, memory cap, firmware class, virtual devices, host kernel,
placement, power policy and security mitigations. Record kernel versions,
Linux configuration, toolchains, optimization flags and scheduler settings.
Keep emulator threads and unrelated load away from the selected core.
Check its SMT sibling and last-level cache group. Pin consistently with
[CPU affinity](https://man7.org/linux/man-pages/man2/sched_setaffinity.2.html).
Measure host CPU time per successful task, peak memory and background work.
Count reserved helper cores even when idle. Include both systems' clients,
case service, supervisors, workers, queue storage and prepared resources.

A Linux host process against an emulated KRS guest would mix two effects.
Keep native, KVM, software emulation, nested VMs and each cloud profile
in separate reports. Validate clocks against an independent elapsed-time
reference. Measure timestamp overhead and resolution before timing short
operations. An interval below reliable resolution needs a better clock or
an aggregate measurement. Never subtract an estimated cost to claim a win.

| Work | Linux candidates to qualify before the comparison |
| --- | --- |
| Fresh worker | Static process launch and a clean single-threaded [fork server](https://man7.org/linux/man-pages/man2/fork.2.html) using copy-on-write. Compare a pre-created one-use worker pool with the same budget and refill rule |
| Local request | Private [Unix sockets](https://man7.org/linux/man-pages/man7/unix.7.html) with `SOCK_SEQPACKET`. Also test bounded shared queues with [futex waits](https://man7.org/linux/man-pages/man2/futex.2.html) if validation, revocation and isolation are equivalent |
| Death and readiness | [Process descriptors](https://man7.org/linux/man-pages/man2/pidfd_open.2.html) monitored alongside the service channel, a readiness event and [absolute timers](https://man7.org/linux/man-pages/man2/timerfd_create.2.html). Close unintended inherited descriptors. Verify the actual peer death and replacement identity |
| Confinement | Minimal descriptor set, separate credentials or an equivalent effective policy, protected memory, no unrelated filesystem or network access and [CPU and memory limits](https://docs.kernel.org/admin-guide/cgroup-v2.html) |

A Linux test process that can still read another worker's case, signal
Heartbeat or keep an old endpoint alive fails qualification. A shared queue
that trusts an untrusted peer's write index fails too. Check effective
[peer inspection policy](https://docs.kernel.org/admin-guide/LSM/Yama.html).
[Syscall filters](https://docs.kernel.org/userspace-api/seccomp_filter.html)
alone cannot establish isolation. Keep such results
as cost breakdowns only. Apply the same tests to KRS.

Tune on separate pilot cases. Retain the best qualifying Linux candidate
per measure and freeze both configurations before evaluation. Publish
every candidate, rejection reason and result. If a previously overlooked
Linux path performs better, rerun the comparison. Avoid a general-purpose
container startup baseline for a single static program.

### What to verify on Linux

- **Clean launch.** Start the fork server before it has seen any task
  input. Inventory all inherited mappings and descriptors. In the pilot,
  put a marker in parent-only memory and an extra descriptor in the
  parent. Neither may be usable by the worker. [Wipe-on-fork](https://man7.org/linux/man-pages/man2/madvise.2.html)
  applies to selected private anonymous ranges. It cannot make a used
  worker a safe template.
- **Data transfer.** For the fresh worker scan also qualify an immutable
  [memory file](https://man7.org/linux/man-pages/man2/memfd_create.2.html)
  containing just the authorized case. Check the size, remove writable
  shared mappings, verify [write, shrink and grow seals](https://man7.org/linux/man-pages/man2/F_ADD_SEALS.2const.html)
  before use and prevent further delegation. Charge preparation and page
  faults. Prove worker exit and no surviving reader before ending the
  job. [Closing the descriptor leaves a mapping valid](https://man7.org/linux/man-pages/man2/mmap.2.html).
  Reject this option if cancellation requires earlier revocation or
  another process can retain access. Keep it out of the warm test.
- **Protection.** Record host and guest CPU features, microcode, SMT
  placement, effective [branch mitigations](https://docs.kernel.org/admin-guide/hw-vuln/spectre.html)
  and [page-table isolation](https://docs.kernel.org/arch/x86/pti.html)
  where applicable. Document the corresponding KRS behavior. Do not
  disable a defense to match an omission. Unknown or weaker protection
  prevents a security-matched claim. The [initial threat model](threat-model.md#residual-risks)
  leaves side channels open.
- **Timing.** Allow Linux its normal [vDSO clock path](https://man7.org/linux/man-pages/man7/vdso.7.html).
  Record the KRS clock path and calibrate each on the chosen [virtual
  hardware](https://docs.kernel.org/virt/kvm/x86/timekeeping.html).
  Compare a batch timed only at its ends with the same batch timed per
  request. If observation changes the winner or threshold decision, report
  the sensitivity and withhold the claim. Batch averages cannot certify p99.

## Where to spend the first engineering effort

1. **Eliminate repeated setup.** Validate the immutable image once and
   prepare a read-only layout per template. At launch recheck template
   identity, live limits and grants. Use bounded pools of clean frames.
   Never clone active handles, secrets, mutable task data, random-generator
   state or a previous task's result. Count zeroing and refill work.
2. **Remove the polling floor.** In a separate event-driven experiment,
   let the supervisor hold one authorized lookup until a new binding,
   cancellation, death, deadline or terminal failure. Its event loop must
   still process faults. Bound the retained reply right, timer and pinned
   destination. Recheck liveness at commit and test readiness racing
   timeout. Compare polling and event delivery on **both** systems.
3. **Shorten the common call.** For a waiting server with a valid address
   space, a short message, no grant and no earlier queued work, evaluate
   a direct handoff only if the scheduler would select the same thread.
   Keep checked copies, call identity, expiry arbitration, preemption and
   resource charging. Fall back before mutation on any failed condition.
   Compare replies, rights, wakeups and resource counts on both paths.
4. **Reduce crossings if they dominate.** Try a combined reply and wait
   only after the baseline works. Specify the outcome when the reply
   commits but the next receive fails. Never repeat the reply. Test a
   ready timer, a higher-priority event, a full table and a dead caller.

Vary one change per study. Collect stage times for dispatch, validation,
mapping, copying, queue wait, execution, notification, revocation and
cleanup in separate instrumented runs. Also compare against a direct
function call as a reference for computation alone. That removes isolation
and cannot enter the Linux score. The [systems research](research.md#performance-evidence)
explains which mechanisms are plausible and where the evidence stops.

### When to change direction

| Pilot finding | Next decision |
| --- | --- |
| Unchanged work takes a tenth of Linux time or more on the serial path | Stop tuning just the kernel. Revisit the work on both systems or record that the target is infeasible for that path |
| A fresh worker spends most of its time in setup | Test an immutable launch template. Discard the result if refill erases the win or a prior task marker is visible |
| Warm calls spend most of their time moving records | Test the fixed service scan before introducing shared writable pages or a new syscall |
| Recovery is dominated by the next poll | Compare event-based discovery first. Measure the remaining fault, cleanup and relaunch costs separately |
| Load misses its latency limit while one service is saturated | Identify the queue, include waiting time and bound each request's work before considering more cores |

## Measurement and decision rule

These proposed constants must be fixed after separate pilots and before
seeing scored results. Save the plan, run order and input set. A change
starts a new study. Never replace a failed attempt with a successful retry.
Set an independent host deadline for each workload, including export.
The 30-second R1 limit cannot cover a multi-step load test. Budget trace
capacity for the planned job count. Check event loss and resource balance
at every step. Keep collection costs comparable. If export runs concurrently,
include its CPU and memory in both profiles.

1. Use 40 independent paired blocks **per measure**, each with fresh Linux
   and KRS guests on the same hardware. Randomize which runs first. Use
   matching inputs and initialization within each block, distinct seeds
   across blocks and the same held-out correctness suite. Record drift,
   order effects, VM pauses, timing resolution and any failed prerequisites.
2. For fresh and warm latency, use a single client with one outstanding
   task. Run 10,000 measured jobs per guest after a declared warm-up.
   Record median, p95, p99, maximum and counts. Average the middle two
   for an even-sized median. For a percentile use the observation at
   rank `ceil(p × count)` in ascending order, starting at one. Use
   `p = 0.99` for p99. For recovery use one **fresh** fault trial per
   guest in a block. Require matching healthy
   controls and the same workload boundaries. Forty recoveries support
   a statement about the typical paired result. Report their maximum and
   every failure. Leave recovery p99 unclaimed.
3. For load, schedule arrivals independently of completion. Measure from
   the **scheduled** release time through the verified result. Include
   generator delay and backlog. Use the same predeclared increasing rate
   grid, arrival pattern and burst cases on both systems. Use at least
   10,000 arrivals and 30 seconds per step. Allow enough clients to
   sustain the schedule. Count cores used for polling and helpers.
4. Propose a 1 ms warm-task p99 limit for the load test. A rate must meet
   that limit with correct answers for all scheduled jobs, zero drops, rejections
   or timeouts, bounded queues, no growing backlog and a live Heartbeat.
   Include drain time in completed jobs per second. Score only the
   unbroken sequence of passing steps from the lowest rate. Report the
   last pass, first miss and a higher confirmation step. Use a grid with at
   most 5% spacing around both limits. If the generator saturates first
   or a limit is unbracketed, the result is inconclusive.
5. For all three latency measures divide Linux elapsed time by KRS elapsed
   time. Use each guest's median for fresh and warm and its single
   interval for recovery. Report the ratio of last passing goodputs. For
   the capacity decision divide the last passing KRS goodput per core by
   the **first failing Linux offered rate** per core. This conservative
   comparison applies to the tested grid. It cannot bound every untested
   rate. A pass after a miss on the higher step calls for a new
   pilot. Distinguish a normal overload miss from a wrong result, policy
   violation or lost evidence. The latter invalidate the comparison.

Require all 40 pairs for the measure. A missing or invalid block prevents
a claim. Compute one decision ratio per complete pair. Publish the
distribution, including the slowest pairs. A proposed claim requires
**at least 28 of 40** ratios strictly above 10 for each named measure.
Exact ties count against the claim. For a fixed measure whose independent
pairs each have at most a half chance of exceeding 10, the [binomial upper tail](https://itl.nist.gov/div898/software/dataplot/refman1/auxillar/signtest.htm)
from 28 through 40 is 0.008295. The [union bound](https://www.itl.nist.gov/div898/handbook/prc/section4/prc473.htm)
over the four prespecified decisions is at most 0.03318. This concerns
typical paired improvement, with no promise for an arbitrary request.
Do not use this rule after repeated peeking, correlated blocks or selecting
winners from extra variants. Report those observations descriptively.

Also require no regression in the median of block p99s for fresh and warm
latency, no missed recovery deadline and no extra core or memory allowance.
Report CPU time, memory and failed attempts even on a passing profile.
Only a new, independently planned dataset can support a different target.

### Synthetic checks for the reporter

| Input | Expected decision |
| --- | --- |
| Linux 120 µs, KRS 10 µs | 12× latency improvement for this pair |
| Linux 10,000 jobs/s, KRS 100,000 jobs/s | Exactly 10×. Does not exceed the strict threshold |
| KRS passes at 103,000/s. Linux passes at 10,000/s and misses at 10,500/s on equal cores | The last-pass ratio is 10.3×. The decision ratio is 9.81×, a miss |
| 27 pairs above 10×, then 28 with all other checks met | First misses. Second qualifies for that measure |
| A 12× median with slower warm p99 or a duplicate effect | No suite claim |
| Speedup only against polling, a cold Linux process or disabled protections | Report the mechanism difference. Repeat against the fastest equivalent baseline |

[Open versus closed workloads](https://www.usenix.org/legacy/event/nsdi06/tech/full_papers/schroeder/schroeder.pdf)
motivate separate latency and capacity tests. [Lancet](https://www.usenix.org/system/files/atc19-kogias-lancet.pdf)
examines generator quality and correlated samples. [Kalibera and Jones](https://arxiv.org/pdf/2007.10899)
distinguish repetition at different experimental levels. Thousands of
requests in one boot do not provide thousands of independent OS comparisons.
