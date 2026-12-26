# Threat model

[Architecture](architecture.md) · [Syscall ABI](syscall-abi.md) · [Plugin manifest](plugin-manifest.md)

**Design review for U1 through R1.** These are proposed protections and
tests. The project has no verified isolation or availability guarantees.

## Assets and trust

Protect kernel control flow, private process memory, the authority attached
to each handle and the ability of unrelated services to make progress.
Preserve enough evidence to distinguish recovery from a reset or lost trace.

Trust the build host, boot image, firmware, emulator, kernel and supervisor.
Run reviewed images only. The [host boundary](research.md#boot-and-observation)
is distinct from the guest process isolation being tested.
The supervisor can deny service within its authority. The host runner and
test instruments must work correctly for results to be meaningful.

Assume a user process can execute arbitrary user-mode instructions, supply
any syscall arguments, loop forever, send malformed messages or fail at
any instruction. Treat Probe and Heartbeat as untrusted for kernel access.
For measurement, use known test builds of both. A compromised witness could
lie about its own progress even with correctly attributed ticks.

## Review matrix

Use the [failure routing table](agent-debugging.md#find-the-first-relevant-file)
to find each case's evidence and proposed implementation files.

| ID | Failure or abuse | Enforcement point | Required negative test |
| --- | --- | --- | --- |
| U1-MEM | Read another process's private data | Kernel page tables and frame clearing | Try reading a foreign-only mapping. Reassign a marked frame and verify zero bytes before reuse |
| U1-LOAD | Overlapping executable and writable segments | Loader validation before mapping | Force overlap after rounding to pages. Require no runnable child or leaked frames |
| U1-PAGING | Retain an alias or stale translation | Page-table builder and invalidation | Reject a writable direct alias of code and a second user mapping of a private frame. Cache a writable mapping, downgrade it and verify a protected write faults before reuse |
| U1-ABI | Return to userspace with invalid privilege state | Trap return and syscall dispatcher | Exercise invalid return context, an unknown operation and preserved argument registers. Require monotonic clock readings and verify [stack owner and fault origin](security-architecture.md#exception-entry-and-failure) |
| U1-STATE | Read prior register state or access a device | Context switch and privilege checks | Check clean entry registers, a trapped vector instruction and a denied user port access in separate guests |
| U1-CPU | Starve Heartbeat | Preemptive scheduler and timer | Spin Probe without syscalls and observe Heartbeat advancing |
| U1-TRACE | Impersonate Heartbeat | Kernel tick permission and attribution | Probe calls `tick` and receives `Denied`. No tick appears |
| I1-COPY | Partial write across a page boundary | Kernel validation of all destination pages | End the reply buffer on a read-only page. Verify `BadAddress` and unchanged bytes |
| I1-SLOTS | Lose work or consume a right after validation failure | Receive and reply transactions | Exhaust receiver slots and verify no dequeue. Retry a malformed reply with corrected bytes and complete once |
| I1-RACE | Deliver expired work or complete a call twice | Ordered [terminal transitions](architecture.md#call-lifetime) | Force timeout before receive, expiry at the boundary, caller exit on the host, reply before death and death with queued and delivered calls. Check the [waiter](architecture.md#a-waiter-must-see-the-event) on both sides of registration |
| I1-QUEUE | Exhaust pending request space | Bounded endpoint queue | Fill one slot, require `Busy` from another client and drain successfully |
| I1-REPLY | Complete a later call with an expired reply | Kernel one-use reply right | Delay reply past timeout, start another call and require `StaleHandle` for the old right |
| R1-GRANT | Obtain authority by claiming Probe's name | Supervisor endpoint policy and kernel grant checks | Give Heartbeat a separate test lookup endpoint with no allowed names. Require a denial reply with no grant |
| R1-READY | Publish a dead or unready instance | One-use signal, deadline and live publication check | Ignore stale or duplicate readiness. Reject an exact-deadline signal. Try a silent starting child and death before publication. Require cleanup and no premature binding |
| R1-ROLLBACK | Leave usable authority after a partial launch or lookup | Transactional launch and grant installation | Fail each allocation stage, exhaust the grant destination, cancel the caller in a host fixture and race grant commit against death in separate runs |
| R1-STRESS | Delay fault delivery by saturating ordinary work | Reserved fault records, preemption and bounded reclamation | Run [interference cases](security-architecture.md#bound-interference) and verify fault delivery and tick gaps against recorded limits |
| R1-IMAGE | Launch the wrong role or exceed quota | Builder validation and kernel launch checks | Run the [manifest mutations](plugin-manifest.md#handoff-and-tests) and [swap valid binaries](image-trust.md#local-research-builds) |
| R1-REUSE | Route an old handle to a replacement | Kernel generation and endpoint lifetime | Call the old handle during cleanup and after backing-slot reuse. Require `StaleHandle` both times |
| R1-CEILING | Supervisor exceeds a launch template | Kernel launch and transfer checks | Request a cross-role grant, then attempt to transfer receive rights to Probe. Reject both and compare actual rights before and after |
| R1-HANG | Echo stays alive but never answers | Call deadline and timer preemption | Require [timeout without restart](recovery.md#live-service-timeout) and continued Heartbeat progress |
| R1-LOOP | Trigger unlimited restarts | Supervisor restart budget | Crash Echo twice. Require the Failed state and no third generation |

Use the [execution model](security-architecture.md#evidence-before-making-security-claims)
to check live permissions. Run fault cases separately from the [paired measurement](recovery.md#paired-trial).
A negative-test grant must be absent from measurement images. Only Probe
may submit `probe_result`. Require `Denied` from Echo and reject duplicate
reports from Probe as part of R1-GRANT. Record the
scenario, expected outcome, observed status, unaffected process progress
and any resource imbalance. A passing crash trial alone cannot establish
resistance to the other cases.

## Agent and host boundary

The [agent workload design](agent-security.md#negative-cases-for-the-host-design)
adds a separate host threat model. A proposed edit, a model decision and a
restored transcript may be wrong or hostile. The trusted operator, evaluator
and evidence collector must remain outside the task's write access. The
[build worker](agent-security.md#from-diagnosis-to-a-verified-fix) must not
inherit control of the host even when it compiles code from the workspace.
An agent-generated image still requires review before local guest execution.

Keep the [original evidence](storage.md#keeping-the-original-failure) across
cleanups and retries. Before any hosted experiment, review [metadata access
and identity](cloud.md#security-conditions). Guest isolation tests cannot
establish that a host action was authorized.

## Residual risks

Timer preemption allows runnable processes to receive CPU time. It does
not guarantee a real-time deadline. A live service that stops replying can
cause timeouts without triggering restart. Fault recovery cannot undo
external side effects or prove that a reply was truthful.

The initial study excludes compromised trusted components, hostile device
DMA, physical attacks, timing side channels, persistent data recovery and
multiple CPUs. Revisit the trust boundary before adding drivers, shared
memory, downloadable executables or concurrent kernel execution.
