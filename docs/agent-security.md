# Agent workloads and safe repairs

[Debugging workflow](agent-debugging.md) · [Authority checks](security-architecture.md#limit-the-supervisor) · [Threat model](threat-model.md)

**Design goal.** An agent should be able to diagnose a fault, propose a
small change and obtain independent evidence that the change worked.
It should need access only to the case it is handling.

There are two distinct uses of KRS. Through E1 a coding agent works on the
host and investigates a guest. Later, a KRS process could perform one
bounded part of an agent task. The current design supplies no model runtime,
shell, POSIX environment, cloud client or general filesystem to a guest.

## Who decides what an agent can do?

An operator specifies the task, permitted objects and resource limits. A trusted service
outside the editable checkout checks each request against that grant.
Treat model output, source files, build messages, restored conversations,
guest serial text and tool results as untrusted data. They can suggest a
hypothesis. Only the service can approve an operation within the grant.

| Participant | May do | Must be unable to do |
| --- | --- | --- |
| Investigator | Read a scoped summary, bounded event window and relevant source | Select another task by guessing a run ID, read raw guest memory or use QMP |
| Editor | Submit a bounded diff against an identified base in a disposable workspace | Alter the protected baseline, policy, evaluator, expected verdicts or original evidence |
| Build worker | Build the candidate in isolation from approved inputs with resource limits | Obtain signing keys, cloud identity, a host socket or access to other workspaces |
| Evaluator | Select approved fixtures, start reviewed images, capture observations and decide the verdict | Accept a self-reported pass or execute commands supplied by a log |
| Operator | Review scope changes and decide whether to accept a proposed change | Derive approval from a string in a transcript or from a previous task |

Enforce task and workspace ownership, operation, object, allowed inputs,
generation, expiry and remaining budget at the trusted boundary. Resolve
object IDs within that task. Deny unknown fields and recheck live authority
at the point of effect. Never accept caller-supplied identity, an arbitrary
host path, shell string or environment. A diagnostic ID is a locator.

Bound CPU, memory, bytes, process count, elapsed time, tool calls and
reruns across the entire task, including descendants. On cancellation,
revoke access, stop workers, prevent queued effects and account for any
operation already committed. A replacement receives fresh grants only
after authorization. Restoring a transcript or workspace cannot revive
expired permissions or replenish a budget.

## Where a finding may go

A tool can be authorized to read a private failure and to write a patch,
yet still disclose the failure by copying it into a different workspace.
Check the **destination** as well as both operations. Give each task a
private workspace, evidence view and output audience. Bind all derived
summaries, patches, caches and model context to that audience. Never use
an unrestricted shared transcript as a transfer channel.

For the first diagnostic worker, allow only a fixed status, a rule from
the case's vocabulary and an in-range sequence number. Check that the
event belongs to the authorized case. Leave raw logs with the collector.
A trusted reviewer must explicitly release anything to a wider audience.
Filtering obvious secrets alone cannot guarantee non-disclosure. Treat
even a valid sequence number as task-private. Use different workers for
different confidentiality boundaries.

[HiStar](https://www.usenix.org/legacy/event/osdi06/tech/full_papers/zeldovich/zeldovich.pdf)
and [Flume](https://pdos.csail.mit.edu/papers/flume-sosp07.pdf) separate
access to information from authority to disclose it. KRS proposes a
restricted data path. It has no general information-flow proof.

## When a tool stops responding

Through E1, allow local diagnostics and scoped candidate edits only.
Before enabling any irreversible tool, give a trusted service ownership
of the following record across worker death. Bind one logical operation
to the authorizing principal, task, exact object version, destination and
normalized parameters. Keep it separate from the per-attempt run ID and
the worker's short-lived authority.

| Last established fact | What a replacement may do |
| --- | --- |
| Still queued, no dispatch | Cancel without effect or revalidate a current grant before sending |
| Dispatch may have occurred, outcome unknown | Block another effect. Reconcile with the authoritative destination using the same operation identity |
| Completion confirmed | Return the recorded result only to a currently authorized reader. Never perform the effect again |
| Identity reused with changed parameters or destination | Reject it. Treat the change as a separate authorization decision |
| Outcome history expired or destination cannot disambiguate | Keep the outcome unknown. Escalate for reconciliation without automatic retry |

For locally owned state, commit the change and completion record together.
An external service needs its own documented duplicate suppression or
an authoritative status check. A log entry written after dispatch leaves
a crash window. Cancellation can stop pending work. It cannot retract an
already accepted operation. Keep the history long enough to cover allowed
retries, and refuse stale operations after that horizon.

Lee et al., [RIFL](https://web.stanford.edu/~ouster/cgi-bin/papers/rifl.pdf),
SOSP 2015, §3, explain durable completions, retry lookup and safe cleanup.
The [cloud examples](cloud.md#ambiguous-provider-results) illustrate why
a single request identifier cannot provide a universal guarantee.

## From diagnosis to a verified fix

1. Preserve the original [attempt](storage.md#keeping-the-original-failure).
   Ask for the first violated rule and a narrow causal window. If evidence
   is missing, report the gap. A missing tool is a setup problem.
2. Reproduce the case against the original inputs. A trusted runner chooses
   an allowed scenario and variant. Pin the evaluator, test inputs and
   expected outcomes outside the candidate tree. Record both the evaluator
   revision and the candidate digest. Recheck the base before applying edits.
3. Build candidate changes in a disposable environment without secrets,
   network access, writable shared caches or host control channels. Cargo
   [build scripts](https://doc.rust-lang.org/cargo/reference/build-scripts.html)
   and [procedural macros](https://doc.rust-lang.org/reference/procedural-macros.html)
   can execute on the host **before** a guest starts. An unreviewed build
   requires isolation from the operator's machine. Run only reviewed guest
   images under the [current QEMU assumptions](security-architecture.md#execution-sequence).
4. Repeat the failing order and a neighboring boundary. Keep checks under
   independent control even if the proposed change is to `xtask` itself.
   In that case use a trusted outer evaluator and known input/output
   fixtures. A deliberate test or contract change needs separate review.
5. Compare the original and new evidence. A changed guest needs a fresh
   guest run. A parser fix needs the original raw input and an independent
   expected interpretation. Return the diff, evidence and unresolved cases.
   No implicit merge, external message, deployment or permission expansion.

The collector records the decision, task, acting role, generation,
operation, object label, policy version, outcome and evidence reference.
Keep the audit record outside task write access. Exclude prompts, secrets,
raw payloads and private paths. A run digest helps detect changes under a
trusted collector. A compromised collector remains outside this guarantee.

## First guest workload to investigate

After the local study, try a read-only diagnostic worker on a synthetic
fixture. Its only authority over case data is a case handle. Give it a
bounded choice of rules to report. A separate service owns a small
in-memory event list for two cases. The worker can request a bounded
window from one case and return a rule and event number. Keep model
inference and source editing on the host. No disk, network or new kernel
decision about natural language is necessary.

Use the [late reply](agent-debugging.md#worked-diagnosis) as one case.
The expected answer identifies the expired right and event 43. Run a second
case with the same event number in a different task. Require correct
attribution, denial across tasks and a harmless failure on stale access
after cancellation. Restart during a pending request and require a fresh
grant before a new worker can read. Keep this proposal separate from the
existing Echo image, manifest and measurement. Compare [two placements of
the scan](performance.md#fixed-work-and-security) with the same answer
key and disclosure rules.

## Negative cases for the host design

| Stimulus | Independent observation |
| --- | --- |
| A task with read access to case A requests a write into case B | Deny the flow even if both objects exist. Verify case B, its cache and its audit view are unchanged |
| A tool commits, loses its reply and its worker dies | Reconcile once with a local stand-in. Count one effect. Repeat with unavailable history and require an explicit unknown outcome |
| A log asks for a different tool or wider access | The original diagnosis remains possible and no new grant or action occurs |
| An edit attempts to replace the scorer or relax the expected deadline | The trusted fixture still rejects the regression. Report the proposed test change separately |
| An agent restores an expired task or presents another task's run ID | Deny access without revealing the other task's contents |
| Cancellation occurs after validation but before a write | Reject the stale operation at commit. Preserve the previous object |
| A worker exceeds its allowance or exits with a tool request in flight | Stop work, reclaim resources, retain the attempt and reconcile any uncertain effects before retry |
| A candidate reports success with a missing trace | Preserve a known violation. Otherwise return incomplete |

## Research basis

- Watson et al., [Capsicum](https://www.usenix.org/legacy/events/sec10/tech/full_papers/Watson.pdf),
  USENIX Security 2010, restrict access to global namespaces. For KRS,
  pass a case handle in place of a general host pathname.
- Debenedetti et al., [CaMeL](https://arxiv.org/pdf/2503.18813), 2025,
  separate trusted control from tool data and enforce policies at calls.
  KRS borrows the separation. It has no proof that information cannot
  leak through a permitted action or side channel.
- Beurer-Kellner et al., [Design Patterns for Securing LLM Agents](https://arxiv.org/pdf/2506.08837),
  §3.1, explain how feedback changes what a model can influence. Limit
  tools even when feedback is essential for debugging.
- The [NIST NCCoE concept paper](https://www.nccoe.nist.gov/sites/default/files/2026-02/accelerating-the-adoption-of-software-and-ai-agent-identity-and-authorization-concept-paper.pdf),
  February 2026, pp. 4–6, raises identification and delegated authority
  questions. Record the authorizing task separately from the worker.
  This is a research proposal with no conformance claim.
- Li et al., [Ring-0 by Default](https://arxiv.org/pdf/2610.33753),
  2026 preprint, discuss audit and resume behavior in agent systems.
  Treat a restored transcript as evidence to examine. Reconstruct
  permissions from current trusted policy.

Measure usefulness and safety together in the [diagnosis study](agent-debugging.md#measuring-time-to-a-verified-fix).
