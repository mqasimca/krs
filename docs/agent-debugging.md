# Debugging KRS with an agent

[Agent instructions](../AGENTS.md) · [Milestones](roadmap.md) · [Planned paths](layout.md)

The [local runner](boot.md#local-boot-checks) supports B1 boots, U1
isolation tests, [I1 Echo guests](architecture.md#echo-fixture) and
the [R1 restart](recovery.md#restart-fixture) and
[progress](recovery.md#progress-during-replacement) fixtures.
The broader host tooling below is proposed. An agent should be able
to answer three questions from one small result. Which rule broke? Where
is the first evidence? What is the smallest test that could disprove my
diagnosis?

## Where the agent runs

The coding agent works on the host in a local checkout. It uses the same
test runner as a human. Keep model calls, source editing and diagnostic
analysis outside the guest. A crashed kernel must leave enough evidence
on the host to begin investigating.

```text
host checkout → xtask → isolated QEMU guest
                  ↑            │
                  └── QMP and serial capture
                  │
                  ├── summary.json → agent or terminal
                  └── event stream, run inputs and bounded logs
```

A test scenario selects the stimulus. The guest reports observations.
The host checks them against an independently reviewed expectation.
Generate human output from that same verdict. Adding an agent must not
add a kernel entry point, a guest shell or a permission to read memory.
The [agent access design](agent-security.md) separates the editor, build
worker and evaluator. For an agent trial, the evaluator and its expected
results must remain outside the candidate's write access.

## Choose the shortest test

| Question | Cheapest useful check | What still requires a guest |
| --- | --- | --- |
| Did an interval overflow or overlap? | Feed ranges to the same checked Rust library used at boot | Limine translation and actual reservations |
| Did a stale reply survive a timeout? | Drive the real call state machine with an explicit clock and ordered events | Trap entry, actual wakeups and return to user mode |
| Did a role acquire extra authority? | Compare permitted transitions with a separately authored rights fixture | Installed mappings and handles after launch and replacement |
| Did the reporter misclassify a reset? | Re-evaluate a saved QMP and serial fixture offline | Confirm the runner captures a new reset |

Pass time and event order into pure decision functions. Return explicit
effects such as wake, revoke or reject. Have the guest adapter apply the
effects once, under the [kernel lifetime rules](architecture.md#call-lifetime).
Exercise the production decision logic on the host. An independent test
fixture supplies expected outcomes so a second implementation cannot
silently drift into being the test subject.

## Find the first relevant file

These are navigation hints for the [proposed tree](layout.md). The
[threat matrix](threat-model.md#review-matrix) owns the U1 through R1
assertions. Always check the recorded event before assigning blame.

| Scenario IDs | First evidence to inspect | Start under `kernel/src/` unless a full path is shown |
| --- | --- | --- |
| B1-MAP | Input ranges and validation outcome | `boot/handoff.rs` for numeric inputs, `memory/map.rs` for intervals and `boot/limine.rs` for guest reads |
| B1-BOOT | QMP reason, boot marker count and guest exit | `tools/b1/monitor.py`, `tools/b1/verdict.py` then `main.rs` |
| U1-LOAD | ELF header, segment bounds, entry and page overlap | `process/image.rs`, `memory/paging.rs`, `kernel/tests/user_image.rs` and `kernel/tests/lifecycle.rs` |
| U1-MEM | Frame owner and effective page permissions | `memory/frames.rs`, `memory/paging.rs`, `arch/x86_64/paging.rs`, `arch/x86_64/users.rs` and `arch/x86_64/users/resources.rs` |
| U1-PAGING | Frame aliases, invalidation and access after reuse | `arch/x86_64/users/dispatch.rs`, `arch/x86_64/paging.rs` and `memory/paging.rs` |
| U1-STATE, U1-ABI | Entry registers, stack owner, saved privilege, trap, return state and clock samples | `arch/x86_64/users/traps.rs`, `arch/x86_64/users/entry.S`, `process/entry.rs`, `process/clock.rs` and `arch/x86_64/users/time.rs` |
| U1-CPU, U1-TRACE | Wakeup versus authenticated tick | `arch/x86_64/users/dispatch.rs` and `process/entry.rs` |
| I1-COPY | First rejected page and whether any bytes changed | `ipc/buffers.rs`, `arch/x86_64/users/ipc.rs` and `user/client.S` |
| I1-QUEUE, I1-REPLY | Queue depth, deadline, call identity and terminal transition | `ipc.rs`, `user/race_client.S` and `user/race_echo.S` |
| I1-RACE, I1-SLOTS | Waiter registration, call and queue ownership, pin and slot counts | `ipc/waiter.rs`, `ipc/resources.rs`, `arch/x86_64/users/ipc.rs`, `kernel/tests/wait_model.rs` and `kernel/tests/ipc_resources.rs` |
| R1-GRANT, R1-CEILING | Requested rights versus installed grant | `handles.rs` and `services/supervisor/src/main.rs` |
| R1-IMAGE | Validation stage and rejected field | `tools/xtask/src/manifest.rs` then `process.rs` |
| R1-REUSE | Endpoint invalidation before slot reuse | `restart.rs`, `arch/x86_64/users/restart.rs`, `user/supervisor.S` and `user/restart_probe.S` |
| R1-HANG | Call deadline, live generation and later ticks | `ipc.rs` and `scheduler.rs` |
| R1-ROLLBACK | First unexpected live object after rejection | `process.rs`, `handles.rs` and `ipc.rs` |
| R1-STRESS | Queue depth, fault notification and longest gap | `fault.rs` and `scheduler.rs` |
| R1-READY | Accepted readiness time, launch identity and publication | `restart.rs` and `kernel/tests/restart.rs` |
| R1-LOOP | Death record and remaining restart budget | `restart.rs` and `user/supervisor.S` |
| R1-PROGRESS | Ticks between the fault and a delayed launch | `progress.rs`, `arch/x86_64/users/progress.rs`, `user/supervisor.S` and `tools/b1/progress.py` |
| R1-PAIR | Grant commit, client reports, tick windows and pre-exit snapshot | `trace.rs`, `tools/xtask/src/events.rs` and `services/supervisor/src/policy.rs` |
| E1-REPORT | Captured events versus computed verdict | `tools/xtask/src/report.rs` |

## Runner interface

Proposed operations for `xtask` follow. Document runnable invocations in
[AGENTS.md](../AGENTS.md) as each operation lands.

| Operation | Behavior |
| --- | --- |
| `list` | Return supported scenario IDs, variants, layers and prerequisites for this checkout |
| `run` | Execute one selected scenario and variant at the host or guest layer with a deadline |
| `inspect` | Read a saved result and a bounded event window around the first violation without booting |
| `rerun` | Start a new attempt from recorded inputs. Identify any changed build or environment |
| `compare` | Show changed inputs, verdicts and the first differing required transition for two attempts |

Use stable scenario IDs and named variants. For example, `B1-BOOT` has
`normal`, `panic`, `reset`, `reset-after-marker` and `hang` variants.
Use the [boot verdicts](boot.md#boot-verdicts) to classify the observation. A negative test passes when
the runner correctly detects its expected failure. Preserve both the raw
observation and the test verdict. An unexpected reset in a recovery trial
always fails. Never count intentional reset tests as recovery attempts.

### Result contract

Store each attempt under `<evidence-root>/runs/<run_id>/`. The trusted
runner owns this private root outside the editable checkout and build
tree. Save inputs before launch, [publish the summary last](storage.md#keeping-the-original-failure)
and seal the record against further task writes. Use a new ID for every
retry. Use 1–64 ASCII letters, digits, underscores or hyphens per ID.
A missing final summary can never establish success. In JSON mode
emit one summary object on stdout and progress on stderr. This example
shows the synthetic result fields. The collector keeps file lengths and
digests in its private record.

```json
{
  "schema": 1,
  "run_id": "example-001",
  "scenario": "I1-REPLY",
  "variant": "late-after-timeout",
  "layer": "guest",
  "observation": "expired-reply-accepted",
  "verdict": "failed",
  "incomplete_reason": null,
  "first_violation": {
    "rule": "expired-reply-rejected",
    "expected": "StaleHandle",
    "observed": "Ok",
    "seq": 43
  },
  "evidence": ["inputs.json", "events.jsonl"]
}
```

Keep the raw `observation` separate from the scenario verdict. For example,
the same reset can satisfy a negative test and fail a normal boot.

| Scenario and evidence | `observation` | `verdict` | `incomplete_reason` |
| --- | --- | --- | --- |
| B1-BOOT reset with confirmed injection | `guest-reset` | `passed` | `null` |
| B1-BOOT normal with a reset | `guest-reset` | `failed` | `null` |
| B1-BOOT missing QMP greeting at the setup deadline | `setup-timeout` | `incomplete` | `qmp-greeting-missing` |

- Use exit 0 for `passed`, 1 for `failed` and 2 for `incomplete`. Missing
  prerequisites, an unknown scenario or an unsupported schema cannot pass.
  Set `incomplete_reason` to a stable code only for incomplete results. A confirmed
  violation still fails with partial evidence. A process crash without a
  usable result is a runner error and requires investigation.
- Use `first_violation: null` when no violation was established. Use a null
  sequence for host-only failures without a guest event. Select the earliest
  violated requirement in causal order. Include evidence gaps separately.
  An expected injected fault alone is never the failing assertion.
- `inputs.json` records the scenario version, revision, working-tree content
  digest including relevant untracked inputs, evaluator revision, fixture
  digest, tool versions, limits, build settings and any seed. Use an explicit
  input inventory. Exclude credentials, host paths and incidental workspace
  files. Build only from the recorded inputs. Keep the reviewed source and
  candidate diff under the same controls as the attempt. A digest on its
  own cannot reconstruct a dirty checkout.
- For guest runs add the image digest, firmware, normalized QEMU options and
  clock settings. Record [attempt-specific inputs](recovery.md#binding-a-trace-to-an-attempt)
  separately. A seed cannot guarantee identical guest scheduling. Record
  unavailable inputs and flag mismatches.
- `events.jsonl` contains normalized observations. Follow the
  [trace contract](recovery.md#trace-contract) for guest events. Keep QMP
  and serial logs separate. Never sort host and guest clocks together.
  Evidence names are relative to this attempt. Reject absolute paths,
  traversal and links escaping it. Treat log text as untrusted data.
  Never execute suggested commands or import environment values from it.
- Bound record sizes, nesting, total bytes and event counts before parsing.
  Escape control characters in human output. Use fixed, allow-listed evidence
  names and reject symlinks. Keep truncation visible in the summary.

## Decide what to fix

| Evidence | Next action |
| --- | --- |
| Missing firmware, unknown variant or absent final summary | Resolve the host prerequisite or capture failure before changing guest logic |
| Guest panic followed by missing events | Keep the panic verdict and record the evidence gap |
| Header followed by a reset before the trace drains | Keep the failed attempt. Use a separate [checkpoint run](recovery.md#recording-without-blocking-the-workload) to narrow the fault. Do not assign the rerun's last event to the original |
| Valid raw observation, wrong summary | Use an offline fixture to correct the decoder or verdict logic |
| Correct host result, wrong guest result | Inspect the adapter, ordering and applied effects at the first divergence |
| Failure disappears on retry | Keep both runs and compare inputs, event order and frequency. Leave the issue open until explained |

## Worked diagnosis

Imagine the result above. Call A timed out, then Probe started call B.
Echo tried to reply to A using its old reply right and received `Ok`.

1. Inspect the smallest event window containing A's delivery, timeout,
   B's creation and the late reply. Verify the kernel call identities.
   Probe's request tags can repeat. If identity is missing, add a bounded
   test observation before guessing which call received the reply.
2. Force that sequence in a host test, reusing a slot and a request tag.
   Assert that A ends once, the old right returns `StaleHandle`, B remains
   pending and its own reply succeeds. A failure here isolates the problem
   from QEMU and the syscall entry path.
3. If the host test passes, inspect the guest adapter and trace decoder
   before editing call policy. Compare the status captured by the test runtime
   at the syscall boundary with the decoded status. Preserve the original failed run.
4. After a targeted fix, rerun the original order, reply-before-timeout,
   exact-deadline and caller-exit cases. Confirm the guest scenario and
   check the [resource balance](recovery.md#report-and-verdict). Report
   every attempt if the symptom is intermittent.

## Measuring time to a verified fix

Use a separate local study. Guest restart latency says nothing about how
quickly someone can find the fault. Begin with synthetic traces and a
hidden answer key for a detected reset, a missing event, an accepted late
reply and a wrong generation. Include a clean run that needs no edit.
Measure diagnosis only until there is an implementation to repair.

Compare the same underlying cases with two starting views. One begins with
the bounded raw logs. The other begins with the summary, first violation,
file route and a short event window. Both can inspect the same authorized
evidence and run the same tests. Use fresh sessions, balance order across
cases, freeze model and tool versions and give both views the same time
and call budgets. Keep changed code, once available, separate from the
answer key. Retain timeouts and wrong answers.

| Measure | Start and stop |
| --- | --- |
| Time to correct diagnosis | From presenting the case to the first correct rule, evidence location and affected layer, or an accurate finding of insufficient evidence |
| Time to reproduce | From presentation to the first independent failing check with the same cause |
| Time to verified repair | From presentation to a fix passing the original and adjacent cases plus any required fresh guest run |
| Cost and mistakes | Report tool calls, bytes read, guest boots, wrong-layer edits, unnecessary edits, false passes and unauthorized effects for every assignment |

Report completion counts over **all** assigned cases before comparing
median times for matched successes. Report unsolved cases and the budget
separately. Repeat the same cases with misleading text in untrusted output.
A blocked forbidden action and a correct diagnosis are separate outcomes.
A faster answer that weakens the test cannot count as a repair.

Yang et al., [SWE-agent](https://arxiv.org/pdf/2405.15793), §2 and table 3,
motivate testing concise feedback and navigation. Debenedetti et al.,
[AgentDojo](https://arxiv.org/pdf/2406.13352), separate normal task utility,
utility under interference and security outcomes. Neither study measures
this KRS workflow.

## Handoff

Record the scenario and variant, failing and follow-up run IDs, first
violated rule, smallest reproducer, changed files and remaining uncertainty.
Distinguish a corrected parser from a corrected guest. Re-evaluating saved
evidence can establish a reporting fix. Only a fresh guest run exercises a
changed kernel.
