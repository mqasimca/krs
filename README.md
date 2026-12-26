# KRS

**Kernel for Resilient Systems**

KRS is a proposed Rust microkernel for isolated services and agent workloads.
An agent should be able to find the first broken rule, reproduce the failure
and verify a fix without gaining unrestricted access to the system.

**Memory safety is the main reason for Rust.** Keep kernel decisions and
service logic in safe Rust. Isolate hardware access behind small, reviewed
interfaces. The [memory safety plan](docs/memory-safety.md) explains the
historical 70% figure and the checks Rust leaves to the kernel.

**The performance goal is 10× Linux** for isolated agent tasks and
recovery. Compare complete work against tuned Linux with the same limits
and protections. The [four tests](docs/performance.md#what-would-be-fast-enough)
cover fresh workers, warm requests, recovery and sustained throughput.
The first candidate moves a bounded diagnostic scan to the userspace
service that already holds the data.

## First research question

**Can one plugin crash and restart while a second service keeps working?**

The first experiment uses three services and a test client. A supervisor
starts Echo and Heartbeat. The client, Probe, sends a request that triggers
an Echo crash. The supervisor starts a fresh instance while Heartbeat
reports its own progress.

> **B1 verified locally · U1, I1 and R1 in progress** · KRS boots in QEMU, isolates user faults and runs a [capability-based Echo exchange](docs/architecture.md#echo-fixture) between separate Ring 3 tasks. The [first supervised restart](docs/recovery.md#restart-fixture) also runs in QEMU. There is no plugin SDK or benchmark result yet.

## What would count as success?

Probe makes a call that Echo accepts before crashing. Probe must get one
`PeerDied` result, lose access through its old handle and receive a correct
reply to a **new** request from the replacement. The same Heartbeat process
must continue running. The [experiment](docs/recovery.md#paired-trial)
compares control and fault runs, with a [separate test](docs/recovery.md#progress-during-replacement)
that deliberately lengthens the outage to make progress observable.

The [research review](docs/research.md#decisions-from-the-review) links
each design choice to a test and explains which conclusions remain open.
KRS starts with stateless services. Recovering a session or undoing a
partially completed write requires a separate design.

## Debugging with an agent

The proposed [debugging workflow](docs/agent-debugging.md) keeps the agent
on the host. A failed test should identify the rule that broke, link to
the relevant observations and point to the smallest test that can reproduce
it. See the [late reply example](docs/agent-debugging.md#worked-diagnosis).
The [diagnosis study](docs/agent-debugging.md#measuring-time-to-a-verified-fix)
would measure time to a verified repair and count false successes.

## Storage and cloud direction

Use a read-only boot image and private memory in the guest. Keep Btrfs
where available on the Linux host for disposable workspaces. Keep evidence
outside the editable tree. Defer a new filesystem until a workload needs
durable guest state.

Establish the experiment locally first. A future AWS or Google Cloud
test can run the same harness on Linux. Direct boot on either provider
requires a separate image, device and security review.

## Start here

| Question | Guide |
| --- | --- |
| How could KRS reach 10× Linux, and what would disprove it? | [Performance research plan](docs/performance.md) |
| Which build is allowed to run with a role's permissions? | [Image trust and verification](docs/image-trust.md) |
| How do we tell a clean boot from a reset? | [Boot and failure detection](docs/boot.md) |
| How should KRS boot, isolate services and recover? | [Security architecture and execution model](docs/security-architecture.md) |
| Which memory bugs should Rust prevent, and what still needs review? | [Memory safety](docs/memory-safety.md) |
| What runs in the kernel and what runs in userspace? | [Architecture](docs/architecture.md) |
| What may an agent read, change or run? | [Agent workloads and safe repairs](docs/agent-security.md) |
| How could we run KRS on AWS or GCP? | [Cloud feasibility](docs/cloud.md) |
| Does KRS need a filesystem? | [Btrfs and storage recovery](docs/storage.md) |
| How do processes call the kernel? | [Syscall ABI](docs/syscall-abi.md) |
| How is a plugin configured? | [Plugin manifest](docs/plugin-manifest.md) |
| Which failures must we test? | [Threat model](docs/threat-model.md) |
| Where should each piece of Rust code live? | [Repository layout](docs/layout.md) |
| What should we build first? | [Roadmap and acceptance tests](docs/roadmap.md) |
| What counts as a successful restart? | [Recovery experiment](docs/recovery.md) |
| Which existing systems informed the design? | [Research and trade-offs](docs/research.md) |
| How do I review a change? | [Contributing](CONTRIBUTING.md) |
| Where should a coding agent start? | [Agent instructions](AGENTS.md) |

## First milestone

The [kernel library](kernel/src/memory/map.rs) validates synthetic physical
memory maps and counts free 4 KiB pages without allocating memory.
The [handoff checks](kernel/src/boot/handoff.rs) validate revision fields
and address arithmetic using numeric inputs before any guest integration. With
rustup installed, run the [map fixtures](docs/architecture.md#boot-memory-map)
on the host and build the same library for bare metal.

```sh
cargo test --locked
cargo build --locked --target x86_64-unknown-none
```

Build the [guest ELF](docs/boot.md#linked-guest) and check its entry,
segment permissions and Limine requests with Python 3.11 or newer.

```sh
cargo build --locked --target x86_64-unknown-none --features guest --bin krs-kernel
python3 -I kernel/tests/check_elf.py target/x86_64-unknown-none/debug/krs-kernel
```

With the [local boot prerequisites](docs/boot.md#local-boot-checks), run
a fresh single-CPU guest from the repository root.

```sh
python3 -B tools/b1/run.py normal
```

A passing normal boot requires one `KRS_BOOT_OK` serial line, a QMP guest
shutdown and exit 33. The runner prints a JSON result and the location
of the saved evidence. Try `reset-after-marker` to see why the marker
alone cannot prove a successful boot.

For [U1](docs/roadmap.md#u1), run `cargo test --locked --test user_image`
to check user ELF layouts. The [memory probe](docs/architecture.md#private-frame-and-page-table-probe)
switches between two page-table roots in QEMU, checks zeroing on reuse
and remaps a virtual address. This probe runs entirely in supervisor mode.

```sh
cargo test --locked --test address_spaces
python3 -B tools/b1/run.py u1-memory
```

With GNU binutils for x86_64, run the [Ring 3 tests](docs/architecture.md#ring-3-fixtures).
In a successful user recovery run, Heartbeat checks that guest time
advanced and its private data survived cleanup before the second tick.
The two terminal tests, `u1-kguard` and `u1-ist`, require the expected
emergency stack label and exit 37. A reset or normal boot fails them.

For a focused [I1](docs/roadmap.md#i1) check, run `cargo test --locked --test ipc --test ipc_resources --test waiters --test wait_model`
and `python3 -B tools/b1/run.py i1-echo --verify tools/b1/reviewed.json`.
Probe checks both empty and 64-byte replies, rejected operations and
revocation. The [five race fixtures](docs/architecture.md#echo-fixture)
also exercise queue saturation, blocked receive, hardware timer expiry,
late replies and Echo death with two clients. Each IPC guest must report
`KRS_IPC_DRAINED` before cleanup. Host tests also check stale rights after
[frame and identity reuse](docs/architecture.md#ipc-resource-accounting).
Echo is a fixed assembly service.

To exercise [R1-REUSE](docs/recovery.md#restart-fixture), run
`cargo test --locked --test restart` and
`python3 -B tools/b1/run.py r1-restart --verify tools/b1/reviewed.json`.
The runner requires the same Heartbeat task to tick before, during and
after a supervisor-managed Echo restart. This check uses a fixed schedule.

For [R1-PROGRESS](docs/recovery.md#progress-during-replacement), run
`cargo test --locked --test progress` and
`python3 -B tools/b1/run.py r1-progress --verify tools/b1/reviewed.json`.
The supervisor delays replacement by at least 50 guest ms. The runner
checks timed Heartbeat calls and reports the largest gap, tick counts
and recovery interval in the `progress` field of `summary.json`.

```sh
for variant in u1-kernel u1-foreign u1-readonly u1-spin u1-vector u1-port u1-unknown u1-downgrade u1-clock u1-return u1-rollback u1-guard u1-kguard u1-ist u1-stacks i1-echo i1-queue i1-wait i1-rxtime i1-timeout i1-death r1-restart r1-progress; do
    python3 -B tools/b1/run.py "$variant" --verify tools/b1/reviewed.json || exit $?
done
```
