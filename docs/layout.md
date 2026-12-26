# Repository layout

[Overview](../README.md) · [Agent guide](../AGENTS.md) · [Milestones](roadmap.md)

## What exists today

The workspace contains a host-tested library, a [guest ELF](boot.md#linked-guest) and a [local runner](boot.md#local-boot-checks). Start with `README.md` for the project,
`AGENTS.md` for task routing and `CONTRIBUTING.md` for review. The [overview](../README.md)
links to every design guide in `docs/`.

## Proposed source tree

Create each path when its first working milestone needs it. The IDs point to
the [roadmap](roadmap.md). Indented files belong to the package above them.

```text
krs/
├── Cargo.toml                    B1  virtual workspace, explicit members
├── Cargo.lock                    B1  pinned dependency resolution
├── rust-toolchain.toml           B1  pinned compiler and guest target
├── boot/
│   ├── plugins/                  R1  one TOML manifest per child role
│   └── limine.conf               B1  image paths and boot settings
├── kernel/
│   ├── tests/boot_handoff.rs     B1  numeric handoff fixtures
│   ├── tests/address_spaces.rs   U1  frame and page-table fixtures
│   ├── tests/ipc.rs              I1  endpoint and buffer cases
│   ├── tests/ipc_resources.rs    I1  ownership and grant reuse
│   ├── tests/support/ipc.rs      I1  discontiguous physical page fixtures
│   ├── tests/waiters.rs          I1  delivery and deadline boundaries
│   ├── tests/wait_model.rs       I1  bounded race schedules
│   ├── tests/progress.rs         R1  deadline ordering and skipped ticks
│   ├── tests/restart.rs          R1  generation and authority checks
│   ├── tests/lifecycle.rs        U1  clock, staging and cleanup
│   ├── tests/user_entry.rs       U1  return and fault attribution
│   ├── tests/user_image.rs       U1  synthetic user executable checks
│   ├── tests/memory_map.rs       B1  public API cases and reference page scan
│   ├── Cargo.toml                B1  freestanding kernel binary
│   ├── build.rs                 B1  guest-only linker arguments
│   ├── tests/check_elf.py        B1  host inspection of the linked guest
│   ├── linker.ld                 B1  kernel image layout
│   └── src/
│       ├── lib.rs                B1  host-testable, hardware-free kernel logic
│       ├── main.rs               B1  entry, startup order, panic path
│       ├── boot/handoff.rs       B1  host-testable revision and span checks
│       ├── boot/limine.rs        B1  revision check and boot protocol adapter
│       ├── memory/map.rs         B1  validate and reserve memory ranges
│       ├── arch/x86_64/
│       │   ├── serial.rs         B1  serial marker and test exit
│       │   ├── paging.rs         U1  hardware page-table operations
│       │   ├── users.rs          U1  fixed Ring 3 launch
│       │   ├── users/traps.rs    U1  interrupt gates and TSS
│       │   ├── users/entry.S     U1  save and restore user frames
│       │   ├── users/time.rs     U1  HPET access
│       │   ├── users/resources.rs U1 inactive frame cleanup
│       │   ├── users/dispatch.rs U1  select the next kernel stack
│       │   ├── users/progress.rs R1  timed task handoffs
│       │   ├── users/progress/trace.rs R1 bounded event capture
│       │   ├── users/restart.rs  R1  fault dispatch and stack clearing
│       │   ├── users/ipc.rs      I1  syscall and interrupt adapter
│       │   └── users/ipc/copy.rs I1  bounded user copies
│       ├── memory/paging.rs      U1  private four-level table builder
│       ├── memory/frames.rs      U1  physical frame ownership
│       ├── process/image.rs      U1  user ELF validation before allocation
│       ├── process/clock.rs      U1  guest nanosecond conversion
│       ├── process/entry.rs      U1  trap and transition checks
│       ├── user/                 U1  assembly fixtures and linker script
│       ├── process.rs            U1  image loading and address spaces
│       ├── trace.rs              U1  bounded test events and guest timestamps
│       ├── scheduler.rs          U1  preemption and wakeups
│       ├── handles.rs            I1  object rights and lifetime
│       ├── ipc.rs                I1  calls, replies and cancellation
│       ├── ipc/buffers.rs        I1  private ranges and snapshots
│       ├── ipc/resources.rs      I1  destination pins, counts and relaunch
│       ├── ipc/waiter.rs         I1  receive registration and wakeup
│       ├── progress.rs           R1  absolute release deadlines
│       ├── restart.rs            R1  publication and restart limits
│       └── fault.rs              R1  child termination and notification
├── crates/
│   ├── abi/src/lib.rs            U1  syscall IDs and status codes
│   ├── runtime/src/lib.rs        U1  userspace entry and syscall wrappers
│   └── protocol/src/lib.rs       I1  service message codecs
├── services/
│   ├── heartbeat/src/main.rs     U1  independent progress witness
│   ├── echo/src/main.rs          I1  stateless request handler
│   └── supervisor/src/
│       ├── main.rs               R1  service lookup and lifecycle
│       └── policy.rs             R1  restart budget and readiness
├── tests/
│   ├── guests/probe/src/main.rs  U1  test client and negative cases
│   ├── fixtures/                 B1  reviewed expectations and synthetic logs
│   └── scenarios/                B1  scenario IDs, variants and stimuli
├── tools/b1/                     B1  local Python image builder, runner and tests
│   └── progress.py               R1  trace replay and timing checks
└── tools/xtask/src/              planned Rust host tooling
    ├── main.rs                   B1  host command dispatch
    ├── scenario.rs               B1  discover cases and select test layer
    ├── result.rs                 B1  verdict, evidence paths and output formats
    ├── manifest.rs               R1  validate and encode launch records
    ├── image.rs                  B1  assemble the boot image
    ├── qemu.rs                   B1  QMP, serial, guest exit and host timeout
    ├── events.rs                 U1  decode bounded guest events
    └── report.rs                 E1  aggregate and compare saved results
```

Each package needs its own `Cargo.toml`. The tree omits repeated manifests,
module declarations and test fixtures. Keep hardware-specific operations
under `arch/x86_64/`. Keep policy in ordinary Rust so it can run in host tests.

## Dependency rules

| Package | Allowed local dependencies | Build context |
| --- | --- | --- |
| `abi`, `protocol` | None | Host tests and freestanding library |
| `kernel` | `abi` | Guest binary and host library tests |
| `runtime` | `abi` | Guest userspace |
| Services and Probe | `runtime`, `protocol`, `abi` | Guest userspace |
| `xtask` | `protocol` for shared decoding if needed | Host with `std` |

The kernel treats service payloads as opaque bytes. Define syscall numbers
in `abi` and service operations in `protocol`. Encode fields explicitly with
fixed widths and little-endian byte order. Never transmit a Rust reference,
`usize`, or the memory representation of a Rust enum across that boundary.

## Build and test placement

- Use a virtual Cargo workspace with an explicit resolver. Start with
  edition 2024 and resolver 3. Pass the guest target to guest builds only.
  The host runner must still have access to `std`.
- Start the kernel with `x86_64-unknown-none`. The [user linker script](../kernel/src/user/user.ld)
  and [entry code](../kernel/src/process/entry.rs) define the fixed profile. Review the proposed syscall register
  map in the [ABI draft](syscall-abi.md). The kernel target alone supplies no userspace runtime.
- Give userspace its own link profile. Start with static relocation, a
  non-PIE link and a code model suited to the selected low user addresses.
  Check the final ELF header for `ET_EXEC` and validate its [load segments](security-architecture.md#before-user-entry)
  before packaging. Test that a position-independent `ET_DYN` image is
  rejected. Confirm the selected target and flags on the pinned toolchain.
- Keep kernel decisions in pure functions with explicit inputs. Exercise
  the public library from [host tests](../kernel/tests/memory_map.rs).
  Use small independent calculations for expected results. Keep focused
  unit tests beside private logic when it needs separate coverage. Keep the boot adapter, panic
  handler, linker script and assembly confined to the guest binary.
  The current fixtures live in `kernel/src/user/` and run through
  `tools/b1/run.py`. The separate guest and scenario trees are planned. Keep disposable build outputs in
  `target/krs/`. Preserve run inputs, logs and reports in the
  [runner-owned evidence root](storage.md#keeping-the-original-failure)
  outside the checkout.
- Apply the [safe crate policy](memory-safety.md#where-unsafe-operations-may-live).
  Keep raw entry symbols in the runtime and the guest kernel binary. The
  guest binary calls the safe kernel library for decisions. Do not compile
  hardware access into that library through a target-specific module.
  Keep [intentional fault stimuli](memory-safety.md#fault-tests-must-have-defined-behavior)
  in the test runtime, with only the selected fixture linked.
  Keep expected permission fixtures
  under `tests/fixtures/`, independent of the manifest compiler.
- Keep runner logic and [attempt artifacts](agent-debugging.md#result-contract)
  on the host. Build the scenario index from the test inputs. Resolve
  each ID to its reviewed fixture and reject duplicate or missing entries.
- Keep bootloader binaries out of source control. Record the [boot inputs](boot.md#boot-inputs)
  with the image builder. Keep the [approved inventory and verifier](image-trust.md#local-research-builds)
  under separate control from the candidate. Store offline QMP and serial fixtures in
  `tests/fixtures/`. Keep their expected verdicts independent of `qemu.rs`.

See [research notes](research.md) for the Rust and boot protocol references.
