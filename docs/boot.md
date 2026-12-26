# Boot and failure detection

[Milestone B1](roadmap.md#b1) · [Memory map cases](architecture.md#boot-memory-map) · [Result format](agent-debugging.md#result-contract)

**B1 local test contract.** A guest can print `KRS_BOOT_OK` and then reset.
The host must distinguish that run from a successful boot. B1 ends at
guest completion. Later milestones use the same observations and continue
through their own final record.

## Boot inputs

Record the compiler, target, linker settings, Limine release and checksum,
protocol commit and base revision, firmware and image digests, QEMU build,
machine type, CPU model, accelerator, RAM, clock options and deadlines.
Choose one tested combination before closing B1. Keep mutable firmware
state private to each attempt. The [research references](research.md#boot-and-observation)
identify the specifications used here. They do not certify a working build.
Use the [image trust review](image-trust.md) to distinguish a trusted local
trial from a verified deployment. UEFI mode alone does not establish the
integrity of boot configuration or modules.

## Linked guest

The [entry](../kernel/src/main.rs) uses the x86_64 System V stack supplied
by Limine. The [linker script](../kernel/linker.ld) places executable code
at `0xffffffff80000000` and retains the [revision and requests](../kernel/src/boot/limine.rs)
on a separate writable page. The adapter checks
the revision and headers before walking the pointer table. It copies up
to 128 descriptors into fixed storage on the bootstrap stack and checks
the direct map arithmetic for usable ranges. Only a valid map with free
pages reaches the success path. The guest allocates no frames.

## Local boot checks

Run from the repository root on Linux. The tested BIOS profile uses
Rust 1.101.0, Python 3.11 or newer, Limine 12.12.0 with
`/usr/share/limine/limine-bios.sys`, GNU mtools 4.0.50, QEMU 11.2.0 and
SeaBIOS 1.17.0. Install the QEMU x86 system binary and firmware including
`bios-256k.bin` and `vgabios-stdvga.bin` in `/usr/share/qemu`. Alternatively
set `KRS_QEMU_PREFIX` to a trusted directory containing `bin/qemu-system-x86_64`,
`lib` and `share/qemu`. TCG needs no KVM device.

```sh
python3 -B -m unittest discover -s tools/b1
python3 -B tools/b1/run.py normal
```

The [runner](../tools/b1/run.py) builds a `b1` profile ELF from a fresh
source snapshot with frozen Cargo inputs, checks its segments and request
bytes, then creates a 16 MiB FAT16 disk with a BIOS loader. It reads back
the kernel, configuration and loader before launch. The VM uses a disk
overlay, Q35 11.2, one `qemu64` CPU, 128 MiB and a five-second deadline
from launch through shutdown. COM1 writes directly to a separate file
while the runner reads QMP. Serial comparison requires exact bytes.

| Variant | Expected guest evidence |
| --- | --- |
| `normal` | One success marker, guest shutdown, exit 33 |
| `panic` | Injection marker, panic line, guest shutdown, exit 35 |
| `reset` | Injection marker, guest reset, exit 0 |
| `reset-after-marker` | Success marker followed by reset injection, guest reset, exit 0 |
| `hang` | Injection marker, uninterrupted observation until the deadline, no guest exit |

Run [all variants](../AGENTS.md#checks-available-now) separately. The
process returns 0 for an expected observation, 1 for a failed scenario
and 2 for incomplete evidence. Each attempt writes a new directory under
`~/.local/state/krs/runs/` with the source snapshot, inputs, disk, logs,
capture, hashes and final summary when available. Retaining each image
costs up to 16 MiB plus logs. The local builder and evaluator share the
operator's account. Read-only files protect against accidental edits.

## Reproduce reviewed B1 images

On the tested Linux profile with Bubblewrap, user namespaces and the
merged `/usr/lib` layout, run the paired check from the repository root.

```sh
python3 -B tools/b1/run.py normal --verify tools/b1/reviewed.json
```

Each invocation starts two isolated builds from one read-only snapshot.
Each gets a fresh private target, home and temporary directory, a private
network namespace and read-only toolchain and system files. The host
[verifier](../tools/b1/verify.py) compares both complete disk hashes
against the selected variant before extracting the packaged ELF. It
checks that ELF against the [reviewed hashes](../tools/b1/reviewed.json)
and records both results in `verification.json`. A mismatch stops launch.
QEMU opens a sealed memory file whose bytes were checked after sealing.

The five B1 fixtures reproduced across both builds. The separate
[U1 memory probe](architecture.md#private-frame-and-page-table-probe)
and [Ring 3 fixtures](architecture.md#ring-3-fixtures) use the same
runner with separate reviewed hashes. Ring 3 builds require GNU `as`
and `ld` for x86_64 and add a Limine executable address request. Selecting the
panic hashes for a normal image failed before launch. The linked
[stack review](memory-safety.md#b1-stack-review) covers these exact ELFs.
For a changed binary, review the linked code and image contents before
changing the expected hashes. An ordinary run without `--verify` can
exercise a new candidate but supplies no independent hash comparison.

This local check assumes a trusted evaluator and pin file. Both are
versioned here. For untrusted changes keep them outside the candidate's
control. It does not implement release authorization, independent host
administration or evidence sealing from the [image trust plan](image-trust.md).

## Handoff to the kernel

1. Request Limine base revision 6 for the first compatibility test. Retain
   the aligned revision tag, requests and delimiters in the loaded kernel.
   Verify support and the actual loaded revision before interpreting
   responses. Stop on an unsupported or unexpected revision. Entry alone
   is insufficient because an older bootloader can enter using a fallback.
2. Require the memory map and higher half direct map (HHDM) responses.
   A response pointer already includes the HHDM offset unless the protocol
   specifies otherwise. Memory map bases are physical addresses. Convert
   once, with checked arithmetic. Never treat a physical base as a Rust reference.
3. Bound the entry count by the adapter's fixed capacity. Check count times
   element size, pointer alignment and range ends before reading. The map
   is an array of pointers. Copy each descriptor into owned storage.
   The trusted bootloader must provide readable backing for these accesses.
   Numeric range checks alone cannot establish pointer validity.
4. Apply the [complete map rules](architecture.md#boot-memory-map) before
   returning frames. Reserve the kernel, modules, bootstrap stack, tables
   and live response storage. Reject a conflict with a proposed allocation.
   Keep bootloader-reclaimable memory reserved for all of B1.
5. Keep maskable interrupts disabled while the interrupt table and stacks
   are unavailable. Emit the marker once, on a complete serial line, only
   after validation succeeds. Ring 3 guests replace the boot mappings using
   the [user entry checks](security-architecture.md#before-user-entry).

Run `cargo test --locked --test boot_handoff` for the [numeric checks](../kernel/src/boot/handoff.rs).
The adapter supplies its storage capacity and relies on the trusted
loader to provide readable backing for each checked span. The host tests use synthetic
addresses and do not establish pointer validity.

Host fixtures for `B1-MAP` include an unacknowledged base revision, missing
response, count one past capacity, offset overflow and each interval case.
Model addresses as numbers in these fixtures. Never construct a deliberately
invalid Rust reference. Guest tests cover the actual adapter and handoff.

### Before exception handling is available

For the proposed x86_64 revision, the [Limine handoff](research.md#boot-and-observation)
provides a bootstrap stack in bootloader-reclaimable memory, with at least
64 KiB in the default case. There is no installed interrupt descriptor
table (IDT) or task state segment (TSS). Masking interrupts cannot prevent
a synchronous processor exception. A fault this early may produce a reset
without a Rust panic or serial output.

Keep B1 within the checked [bootstrap stack budget](memory-safety.md#kernel-stack-bounds).
Do not count a reset as proof that the panic handler ran. Add an offline
B1-BOOT fixture with a reset after release from pause and before any
serial output. Expect a failed normal boot with an unknown internal cause.
A missing monitor record alone leaves the outcome incomplete. Keep full
[exception entry](security-architecture.md#exception-entry-and-failure) in U1.

## Host observation

1. Start the host deadline **before** launching QEMU. Use one vCPU, `-S`,
   `-no-reboot` and `-nic none`. Keep serial, QEMU diagnostics and QMP on
   separate channels. Capture serial from launch. Give the runner exclusive
   access to a private QMP Unix socket.
2. Read the QMP greeting. Send `qmp_capabilities` and require success.
   Require `query-status` to report `running: false` before sending `cont`.
   Use distinct command IDs and handle events interleaved with replies.
   QMP suppresses events during negotiation.
3. Arm reset detection **before writing** `cont`. Require its matching
   success reply. Keep reading both streams concurrently until QEMU exits
   and buffered output is drained under the deadline. A reset can arrive
   before the command reply or after the marker.
4. For the proposed x86 test device, configure `isa-debug-exit` explicitly
   at port `0xf4` with size 4. Reserve that port for the kernel. After the
   last required serial record, wait a bounded time for the transmitter
   to drain. Use a non-returning exit path. Write `0x10` for success. The
   [reference implementation](research.md#boot-and-observation) requests
   guest shutdown with status `(value << 1) | 1`, so expect process exit
   **33** and QMP `SHUTDOWN` with reason `guest-shutdown`. Confirm both
   on the pinned build. The panic path emits a fixed `KRS_PANIC` line
   without private data and requests `0x11` (exit 35). After either write,
   keep maskable interrupts disabled and halt in a loop until QEMU stops.
   A shutdown request can return to guest code. No path may fall through.
5. Save raw observations even on failure. On timeout terminate the runner's
   own VM, reap it and record the timeout before interpreting cleanup events.
   Never turn a monitor disconnect into a successful run by reconnecting.

## Boot verdicts

Use these as offline fixtures and exercise the supported faults in QEMU.
Classify the observation first. A deliberate negative test passes only when
the expected fault is established. The normal boot requires all success
conditions and no conflicting evidence.

Apply the following rows in order. Record the first established violation
and any missing evidence separately. A deadline bounds the whole run,
including setup. Distinguish failure to establish observation from an
observed guest that fails to finish.

| Observation | Classification for a normal boot |
| --- | --- |
| Panic record, `RESET` or `SHUTDOWN` with reason `guest-reset` once armed, or a second success marker | Failed even if a command reply or log tail is missing |
| Confirmed execution followed by a wrong process exit or unexpected shutdown, independent of runner cleanup | Failed even if serial or QMP evidence is truncated |
| Missing prerequisite, stalled negotiation, unacknowledged `cont` or capture loss with no established violation | Incomplete with a reason. Never infer a guest hang from a broken monitor |
| Deadline expires with execution confirmed, live capture and no guest completion | Failed by timeout |
| Complete capture with the required boot marker absent | Failed |
| One exact marker, complete capture, expected shutdown and exit | Passed |

For setup fixtures, stall the greeting, capability reply and `cont` reply
separately. Test a reset before the `cont` reply, another after the marker
and a truncated monitor stream. After confirmed execution, truncate
serial capture and give the host exit 37. Require failure. Repeat with
exit 33 and no other violation. Require incomplete. Ignore exits caused
by the runner terminating its own VM when deciding the primary outcome.

Verify that a sentinel after the exit helper is unreachable. A panic
variant requires the panic marker and expected failure exit before the
deadline. Require an injection marker
before accepting a deliberate hang or reset. A different fault or
incomplete evidence cannot pass that negative test. Keep the [scenario
verdict](agent-debugging.md#runner-interface) separate from the observation.
