# Research and trade-offs

[Design](architecture.md) · [Execution model](security-architecture.md) · [Acceptance tests](roadmap.md)

**Design review, December 2026.** Keep the first experiment small. A fixed
boot image, isolated native processes, one stateless server and a separate
supervisor are enough to ask whether a fresh server can answer while another
process progresses. Nothing here establishes that KRS boots, enforces its
policy or meets a timing target.

The [B1 map cases](architecture.md#boot-memory-map) are specific enough
to implement first. Guest boot still needs a tested toolchain and firmware
combination. Later decisions about user entry, management operations and
measurement limits belong to their [milestones](roadmap.md#questions-to-resolve-before-expanding-scope).

## Decisions from the review

| Question | Decision | How to challenge it |
| --- | --- | --- |
| What would 10× faster mean? | Target complete isolated agent operations on [four measures](performance.md#what-would-be-fast-enough) | Give Linux the same batching, clean workers and event delivery. Use the [pilot results](performance.md#when-to-change-direction) to decide which costs can be removed |
| Can a build be reproduced and still be wrong? | Bind reviewed inputs, expected roles and exact bytes [outside the editable tree](image-trust.md#local-research-builds) | Swap two valid executables without changing their role labels. Reject before launch |
| Why choose Rust? | Prevent memory errors by default and isolate unsafe operations | Try a [late write after frame reuse](memory-safety.md#a-cancellation-that-could-corrupt-the-next-process) and examine each exception |
| What does a successful boot prove? | Require an observed VM lifecycle as well as a serial marker | A reset or a monitor gap after the marker must prevent a pass in [B1](boot.md#boot-verdicts) |
| Can a plugin inherit access through a second mapping? | Inspect all aliases and retire old translations before frame reuse | [U1](security-architecture.md#before-user-entry) must reject a writable direct alias of executable code |
| Can a late reply complete the wrong call? | Bind the right to one live call and expire it at the deadline | Reuse a slot and request tag in [I1](architecture.md#call-lifetime) |
| Can safe Rust miss a wakeup? | Treat wait registration and the final condition check as one transition | [Force an event between check and sleep](architecture.md#a-waiter-must-see-the-event), then retire and reuse the queue |
| Is a replacement equivalent to restored service? | Observe publication and a new valid reply separately | A published server that never responds fails [R1](recovery.md#paired-trial) |
| Did unrelated work run during recovery? | Count actual Heartbeat calls between events | A short interval can be uninformative. Use the separate [progress test](recovery.md#progress-during-replacement) |
| Is the timing claim reproducible? | Preserve pair order, configuration and failed attempts | Recompute paired differences and check order effects in [E1](recovery.md#report-and-verdict) |
| Does the agent help? | Offer bounded evidence and a way to replay the first violation | [Compare time and false successes](agent-debugging.md#measuring-time-to-a-verified-fix) with the same cases and budgets |
| Can an agent change its own score? | Keep the evaluator and original evidence outside task control | Attempt to [weaken an expectation](agent-security.md#negative-cases-for-the-host-design) and rerun the original test |
| What if a tool completes just before its worker dies? | Preserve [operation identity and unresolved effects](agent-security.md#when-a-tool-stops-responding) outside the worker | Lose the acknowledgment, restore an old workspace and attempt a second launch |
| Do we need a filesystem? | Keep writable state on the host through E1 | Require a [concrete persistent operation](storage.md#when-to-revisit-guest-storage) before comparing guest storage designs |
| Can this run in the cloud? | Evaluate a Linux host before a native guest | Check [each provider and configuration](cloud.md) separately, including a negative boot and denied metadata access |

## Paper review

### Isolation and authority

- Gernot Heiser, [The seL4 Microkernel, an Introduction](https://sel4.systems/About/seL4-whitepaper.pdf),
  revision 1.4.1, chapters 3–5. Capabilities can restrict delegation.
  Revoking many derived rights can take multiple steps. In KRS, make a
  dead endpoint unusable in one transition, then reclaim its resources in
  bounded batches. Check a stale call **during** cleanup.
- DeLong and Rudina, [MILS Architectural Approach](https://www.digitaltwinconsortium.org/pdf/MILS-Architectural-Approach-Supporting-Trustworthiness-of-IIoT-Solutions-Whitepaper.pdf),
  IIC white paper, §§2.2.3 and 2.3.1. A policy describes allowed channels
  as well as separated resources. Treat replacement as a change of
  instance within a fixed policy. Check data flow, management access and
  instrumentation separately. KRS claims no partitioning certification.
- Klein et al., [seL4: Formal Verification of an OS Kernel](https://trustworthy.systems/publications/nicta_full_text/1852.pdf),
  SOSP 2009, §4. The original refinement result has explicit assumptions
  about boot, hardware, assembly and compilation. Check the [verified
  configurations](https://docs.sel4.systems/projects/sel4/verified-configurations.html)
  when evaluating seL4 itself. A KRS test run establishes observations
  for its particular build.
- Sewell et al., [seL4 Enforces Integrity](https://trustworthy.systems/publications/nicta_full_text/4709.pdf),
  §3. Protecting data and confining authority are separate obligations.
  Compare who holds which operation on which object. The same handle
  count can hide a change from call to receive authority.
- The [NICTA initialiser report](https://trustworthy.systems/publications/nicta_full_text/5926.pdf)
  describes work in progress. The subsequent paper by Boyton et al.,
  [Formally Verified System Initialisation](https://trustworthy.systems/publications/nicta_full_text/7047.pdf),
  §§4–6, relates a declarative description to the resulting system under
  stated assumptions, including restrictions on concurrent execution.
  KRS must test both initial grants and changes while other processes run.
  Keep the permission fixture independent of the manifest compiler.

The [Microkit manual](https://docs.sel4.systems/projects/microkit/manual/latest/)
illustrates fixed protection domains and channels. Consider an existing
seL4 platform first if deployment assurance is the goal. Building KRS
lets us study how the kernel itself creates and retires a process.

### Rust and process memory

The [memory safety plan](memory-safety.md#what-the-evidence-says) compares
Microsoft, Chromium and Android data. Follow the joint CISA and partner
paper [The Case for Memory Safe Roadmaps](https://www.cisa.gov/sites/default/files/2023-12/The-Case-for-Memory-Safe-Roadmaps-508c.pdf),
pp. 14–15, by identifying high-risk boundaries, tying each to a milestone
and classifying defects. The product data motivate a language choice.
They cannot supply a KRS failure rate.

Jung et al., [RustBelt](https://plv.mpi-sws.org/rustbelt/popl18/paper.pdf),
POPL 2018, §1.2, prove safety for a modeled subset of Rust and specify what
a library using unsafe operations must establish to extend it safely.
For KRS, review the interface available to any safe caller, including
[forgotten values and canceled operations](memory-safety.md#a-cancellation-that-could-corrupt-the-next-process).
The paper provides no proof for a particular KRS adapter.

Peng et al., [ASTERINAS](https://www.usenix.org/system/files/atc25-peng-yuke.pdf),
USENIX ATC 2025, §§4.2–4.3, track frame ownership and mediate access to
memory that can change outside Rust. Borrow the interface discipline.
KRS still assumes arbitrary native user instructions and needs hardware
protection between processes. See Rust's [slice safety requirements](https://doc.rust-lang.org/core/slice/fn.from_raw_parts.html)
and the [Linux Rust guidelines](https://docs.kernel.org/rust/coding-guidelines.html).
Adjacent virtual pages alone do not justify constructing a Rust slice.

The [ELF program header specification](https://gabi.xinuos.com/v42/elf/07-pheader.html)
defines load sizes, alignment and zero fill. KRS adds a narrower static
image profile. Review effective permissions against the [Intel system
programming guide](https://www.intel.com/content/www/us/en/developer/articles/technical/intel-sdm.html)
(volume 3, especially §4.10.4 on invalidation), the [seL4 mapping tutorial](https://docs.sel4.systems/Tutorials/mapping.html)
and the [Linux TLB flushing contract](https://docs.kernel.org/core-api/cachetlb.html).
A correct page table snapshot can coexist with a stale CPU translation.
Test actual access after the mapping changes.

### IPC and lifetime

The seL4 [fault handling](https://docs.sel4.systems/Tutorials/fault-handlers.html),
[capability](https://docs.sel4.systems/Tutorials/capabilities.html) and
[IPC](https://docs.sel4.systems/Tutorials/ipc.html) tutorials illustrate
fault delivery, explicit authority and one-use replies. KRS uses a private
lookup endpoint per client, bounded queues and an absolute deadline.
After lookup the supervisor leaves the request path.

Zircon's [channel call documentation](https://fuchsia.dev/reference/syscalls/channel_call)
describes the risk of reusing a transaction ID while a late reply remains
possible. In KRS a request tag is diagnostic. A reply right identifies a
single call even if Probe repeats the tag. Retire a slot before a generation
could wrap. Test cancellation with a pending grant as well as ordinary data.

Tang et al., [Converos](https://www.usenix.org/system/files/atc25-tang.pdf),
USENIX ATC 2025, figure 4, describe a lost wakeup in a Rust kernel when
the queue holding a waiter became unreachable. KRS has different queues.
Use a [bounded host model](architecture.md#a-waiter-must-see-the-event)
to challenge the state transitions before optimizing the wait path. Keep
ownership checks and scheduling tests separate.

### Recovery and time

- Herder et al., [Reorganizing UNIX for Reliability](https://www.cs.vu.nl/~ast/Publications/Papers/acsac-2006.pdf),
  §§3–5, and [Roadmap to a Failure-Resilient Operating System](https://www.usenix.org/system/files/login/articles/618-herder.pdf),
  pp. 17–18. MINIX can replace an unresponsive driver. Its Ethernet
  experiment also illustrates how a client can wait for retransmission
  after the driver has restarted. Measure both intervals in KRS. Only a
  reported death triggers replacement. A live, spinning Echo stays in its
  original generation while the call times out.
- David et al., [CuriOS](https://www.usenix.org/legacy/events/osdi08/tech/full_papers/david/david.pdf),
  OSDI 2008, §§4.3–4.4. Separating client state helps reconstruct a server.
  Recovery still risks repeating visible effects. KRS tests a stateless
  Echo. A service with sessions needs a state owner and a consistency test.
- Candea et al., [Microreboot](https://www.usenix.org/legacy/events/osdi04/tech/full_papers/candea/candea.pdf),
  OSDI 2004, §2. Component restart, reintegration and retry depend on
  different properties. Request 11 can have taken effect before the fault.
  Return its outcome once. Use a fresh request 12 to test restored service.
- Lyons et al., [Scheduling-Context Capabilities](https://trustworthy.systems/publications/full_text/Lyons_MAH_18.pdf),
  EuroSys 2018, §§3.4–3.5. Work requested from a server also consumes CPU.
  Exercise request floods separately from a spinning client. Round-robin
  preemption supplies no per-client service budget.
- Duplyakin et al., [Avoiding the Ordering Trap in Systems Performance
  Measurement](https://www.usenix.org/system/files/atc23-duplyakin.pdf),
  USENIX ATC 2023, §§8–9. Trial order can change comparative results.
  Balance first arms, save the chosen order and report results by order.
  The proposed number of pairs and timing limits are KRS design choices.

## Boot and observation

The [Limine protocol snapshot](https://github.com/Limine-Bootloader/limine-protocol/blob/877c2d4c50e170575f8b8e7fbf7b8fa89b1dc157/PROTOCOL.md)
covers revision acknowledgement, pointer conventions, the initial direct
map and memory map guarantees. It permits overlapping reserved ranges.
It also describes writable, executable direct mappings at handoff. Review
these rules again when pinning the bootloader for [B1](boot.md).

The [QEMU firmware configuration specification](https://www.qemu.org/docs/master/specs/fw_cfg.html)
describes user-provided items, PIO reads and the big-endian file directory.
The [trial inputs](recovery.md#binding-a-trace-to-an-attempt) keep identity
and fault selection separate from the boot image.

The [QMP specification](https://www.qemu.org/docs/master/interop/qmp-spec.html)
defines negotiation and asynchronous messages. The [QMP reference](https://www.qemu.org/docs/master/interop/qemu-qmp-ref.html)
defines reset and shutdown reasons. The [QEMU 10.2 debug exit source](https://github.com/qemu/qemu/blob/v10.2.0/hw/misc/debugexit.c)
explains the proposed exit status. The [run-state implementation](https://github.com/qemu/qemu/blob/v10.2.0/system/runstate.c)
handles shutdown requests in the main loop. The [invocation guide](https://www.qemu.org/docs/master/system/invocation.html)
and the [Rust OS testing chapter](https://os.phil-opp.com/testing/)
cover guest control and test exit. Confirm behavior against the chosen
build with positive and negative guests.

QEMU's [security guidance](https://www.qemu.org/docs/master/system/security.html)
excludes TCG from its guest isolation guarantees. Run only reviewed test
images. [Instruction counting](https://www.qemu.org/docs/master/devel/tcg-icount.html)
does not model physical CPU cycles. Keep timing conclusions specific to
the recorded accelerator and clock. The Linux [timekeeping guide](https://docs.kernel.org/timers/timekeeping.html)
distinguishes time measurement from interrupt delivery. A clock advanced
only by scheduler interrupts can hide exactly the delay this experiment
is meant to detect.

### Kernel stacks

The [Intel system programming manual](https://www.intel.com/content/www/us/en/developer/articles/technical/intel-sdm.html),
vol. 3A, revision 093, §§7.14.4–7.14.5, distinguishes a privilege
stack switch from switching to a dedicated stack for a specific vector.
Linux documents [IST nesting constraints](https://docs.kernel.org/arch/x86/kernel-stacks.html)
and [guarded stacks](https://docs.kernel.org/mm/vmalloced-kernel-stacks.html).
Check [kernel fault attribution](security-architecture.md#exception-entry-and-failure)
and [stack bounds](memory-safety.md#kernel-stack-bounds) independently.

## Performance evidence

The [10× Linux target](performance.md) needs a new comparison. Published
speedups apply to the systems and baselines in each paper.

| Research | What matters for KRS |
| --- | --- |
| Liedtke, [Improving IPC by Kernel Design](https://cgi.cse.unsw.edu.au/~cs9242/20/papers/Liedtke_93.pdf), §5.3.5, and Elphinstone and Heiser, [From L3 to seL4](https://www.cs.cmu.edu/~gibbons/15-712/papers/elphinstone13.pdf), §4.3 | Direct handoff can save dispatch work. Preserve scheduling decisions and check the impact on other services |
| [seL4 fast path](https://docs.sel4.systems/Tutorials/ipc.html) and [published timings](https://sel4.systems/performance.html) | Short messages, ready address spaces, scheduling and capability transfer matter. A call and a reply are separate measurements. The Skylake row discloses a disabled mitigation |
| Peng et al., [ASTERINAS](https://www.usenix.org/system/files/atc25-peng-yuke.pdf), §6.1, table 7 and figure 5 | They measured a 1.08× normalized geometric mean in the microbenchmarks and 0.85× for SQLite. Rust alone gives no 10× forecast |
| Narayanan et al., [RedLeaf](https://www.usenix.org/system/files/osdi20-narayanan_vikram.pdf), OSDI 2020 | Its domains rely on language safety. KRS assumes arbitrary user instructions, so retaining independent address spaces is part of the comparison |
| Oakes et al., [SOCK](https://www.usenix.org/system/files/conference/atc18/atc18-oakes.pdf), §4.2, and Holmes et al., [Spice](https://www.usenix.org/system/files/osdi26-holmes.pdf), OSDI 2026 | Forking a clean template and restoring state from disk remove different costs. Compare like starting conditions. Recreate [instance-specific state](https://docs.aws.amazon.com/lambda/latest/dg/snapstart-uniqueness.html) after cloning |
| Yu et al., [PushdownDB](https://arxiv.org/pdf/2002.05837) | Moving a restricted operation toward its data can reduce transfer. Their setting is remote storage. Test the idea locally with a fixed case scan and charge all work to the task |
| Fried et al., [Junction](https://www.usenix.org/system/files/nsdi24-fried.pdf), NSDI 2024, §4.1 | A runtime can share an address space with work in the same failure domain. Keep KRS authority checks and the case store outside a worker that may execute arbitrary instructions. Instance density is a separate metric |
| Ousterhout et al., [Shenango](https://www.usenix.org/system/files/nsdi19-ousterhout.pdf), NSDI 2019 | A dedicated polling core is a resource cost. Include it in any throughput comparison. Start with one vCPU per guest |

## Trace capture

Zhang et al., [The Benefit of Hindsight](https://www.usenix.org/system/files/nsdi23-zhang-lei.pdf),
NSDI 2023, §§3–4, describe buffering evidence locally and deciding later
what to retrieve. Their buffers can expire. A missing request transition
would invalidate a KRS measurement. Keep every required event for a bounded
trial and distinguish confirmed overflow from unexplained capture loss.

The Linux [ring buffer design](https://docs.kernel.org/trace/ring-buffer-design.html)
distinguishes reserving space from committing a valid record and explains
nested writers. The [crash tracing guide](https://docs.kernel.org/trace/debugging.html)
warns about slow serial dumps. The [QEMU serial model](https://github.com/qemu/qemu/blob/v10.2.0/hw/char/serial.c)
also handles host write backpressure. [Defer bulk export](recovery.md#recording-without-blocking-the-workload)
until after measurement. A reset can still destroy unsent guest evidence.
Do not assume a configured baud rate predicts QEMU throughput.

[seL4 notifications](https://docs.sel4.systems/Tutorials/notifications.html)
can combine pending signals in a bit field. Waking a waiter alone does
not establish the number or timing of service executions. KRS uses
individual tick records and [host-side counting](recovery.md#observation-windows).

## Build and diagnostics

The [freestanding target guide](https://doc.rust-lang.org/rustc/platform-support/x86_64-unknown-none.html),
[no_std introduction](https://doc.rust-lang.org/embedded-book/intro/no-std.html)
and [Cargo workspace reference](https://doc.rust-lang.org/cargo/reference/workspaces.html)
inform the [package layout](layout.md). The [target definition](https://github.com/rust-lang/rust/blob/main/compiler/rustc_target/src/spec/targets/x86_64_unknown_none.rs)
supports position-independent executables and a kernel code model. Check
[relocation settings](https://doc.rust-lang.org/rustc/codegen-options/index.html#relocation-model)
and inspect the linked user image. Keep the host runner on `std`.
Use explicit codecs because Rust's [default type layout](https://doc.rust-lang.org/reference/type-layout.html)
can vary. Follow the [AGENTS.md convention](https://agents.md/) for task
routing and keep [runnable checks](../CONTRIBUTING.md#documentation-checks)
separate from the proposed guest commands.
