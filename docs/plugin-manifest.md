# Plugin manifest

[Architecture](architecture.md#initial-grants) · [Threat model](threat-model.md) · [Recovery](recovery.md)

**Draft v1 for R1.** A manifest describes one child in the fixed boot image.
The trusted image builder owns the policy. Plugins cannot supply manifests
at runtime. The supervisor itself is launched by the kernel.

## Example

Proposed path `boot/plugins/echo.toml`. This example is illustrative and
the resource values need measurement before adoption.

```toml
schema = 1
abi = 1
name = "echo"
image = "echo"

[limits]
private_pages = 256
handles = 8
queue_depth = 1

[restart]
max_restarts = 1
ready_timeout_ms = 100
```

## Parsing and authority

Parse once on the host. Require every field exactly once, reject unknown
keys and tables, and reject incorrect types without coercion. Report the
manifest, field and reason before assembling an image.

| Field | Validation |
| --- | --- |
| `schema`, `abi` | Integer 1 for this draft. Reject a mismatch with the selected runtime |
| `name` | Unique service name from the role table below |
| `image` | Must match the role name and resolve to one approved executable in the build inventory. Never interpret as a path |
| `limits.private_pages` | Positive integer counting private 4096-byte frames, including stacks |
| `limits.handles` | Positive integer covering initial grants and peak transient rights |
| `limits.queue_depth` | Positive integer per inbound request endpoint. No endpoint is created by this field |
| `restart.max_restarts` | Integer matching the role's restart count |
| `restart.ready_timeout_ms` | Integer matching the role's readiness timeout in guest milliseconds |

Require exactly one instance of each role in the R1 test image. Use checked
integer arithmetic for totals and unit conversion. Reject limits exceeding
the selected experiment budget, including endpoint buffers and reserved
fault records. Keep replacement within quota by reaping the old instance
before allocating its successor. Account separately for kernel-owned
objects. A private frame quota alone cannot bound page tables, kernel
stacks, queued messages, timer entries or trace storage.

In the proposed R1 workload, Echo needs at least two slots for its receive
right and either readiness or one reply. Release readiness before service.
Probe needs its private lookup right and space for two simultaneous Echo
call handles during the control arm. Validate the peak for each selected
fixture, including any additional transient rights.

| Role | Restarts | Ready ms | Initial policy | Failure |
| --- | ---: | ---: | --- | --- |
| `echo` | 1 | 100 | Own receive endpoint and one readiness signal | [Restart protocol](recovery.md#lifecycle) |
| `probe` | 0 | 0 | Private lookup restricted to Echo and self-reporting in the R1 test image | Fail trial |
| `heartbeat` | 0 | 0 | Timer and self-attributed tick | Fail trial |

The table selects a fixed policy from the [initial grants](architecture.md#initial-grants).
No manifest field grants arbitrary rights. Common runtime calls such as
clock, sleep and exit remain available to all three roles. A Probe fault
or premature exit fails the trial. Its normal exit after the full [paired
sequence](recovery.md#paired-trial) is the final observation point. Only
the host can determine success from the captured evidence.

## Handoff and tests

The [restart fixture](recovery.md#restart-fixture) uses compiled templates.
The [build script](../kernel/build.rs) links one ELF per role. The launcher
validates all four before user entry. The role-to-image association comes
from the reviewed image and the slots are fixed. No manifest bytes are
accepted by this guest.

For the paired experiment the builder should emit validated launch records alongside the approved
executables. The kernel checks record bounds, version, image identity and
resource ceilings before handing the supervisor
[launch handles](security-architecture.md#limit-the-supervisor). Each
handle binds an image and its permitted operations as one unit. The
supervisor cannot add rights. In the first R1 image, require all mandatory
role grants before making a child runnable. Refuse a requested subset
that would omit a mandatory grant.

Specify the binary record layout before loading external records. Include a version, record count,
lengths, role and image identifiers, and field widths. Define byte order,
reserved bits and maximum table size. Check all extents with bounded
arithmetic, reject overlap, duplicate or missing roles and unknown values,
and validate the entire table before creating the first child. Keep one
reviewed byte fixture independent of the encoder.

| Mutation of an otherwise valid image | Expected result |
| --- | --- |
| Swap Echo and Probe image names | Reject role mismatch |
| Add `rights = ["spawn"]` | Reject unknown key |
| Add a second Echo manifest | Reject duplicate role |
| Set `queue_depth = 0` | Reject invalid capacity |
| Set Echo to one handle or Probe to two in the paired image | Reject an insufficient peak. Test the exact minima of two and three respectively |
| Set `abi = 2` | Reject incompatible runtime |
| Attempt a second launch while the first instance lives | Reject without changing either pool |
| Truncate a launch record after host validation | Reject malformed record in the guest before launch |
| Remove a mandatory grant or request a different role's grant | Reject before a child becomes runnable |
| Fail after mapping a frame, installing a handle or creating an endpoint | Unwind all allocations, leave no published binding and preserve unrelated pools |
| Exhaust a destination table while granting a valid lookup | Complete both sides with `NoSpace`, install nothing and reclaim the reply slot |

Compare [actual rights and mappings](security-architecture.md#evidence-before-making-security-claims)
against the independent fixture before and after each failed operation.
Exclude permissions unique to negative tests from the measured image.
Keep the reviewed tick and result-reporting permissions in both arms.

Structural checks cannot authenticate a malicious replacement image.
The first experiment trusts image provenance. Check the [actual executable
and role binding](image-trust.md#local-research-builds) independently of
the identifiers in the launch record. Keep release verification outside
the candidate builder.
