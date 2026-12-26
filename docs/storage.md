# Storage and recovery

[Boot contract](boot.md) · [Run evidence](agent-debugging.md#result-contract) · [Cloud guests](cloud.md)

**Keep Btrfs on a Linux host where it is already available. Defer a new
filesystem.** The first experiment needs reproducible images, private
scratch space and trustworthy records of a failure. None requires a
writable guest disk.

## Which system owns the bytes?

| Data | Owner through E1 | What survives a restart |
| --- | --- | --- |
| Source and candidate edits | Host, with a separate disposable workspace for each proposed repair | Preserve the original inputs and diff outside the workspace being reset |
| Boot image and executable modules | Host builder and bootloader. Supply a read-only image to QEMU | Every trial starts fresh. Firmware scratch belongs to one attempt |
| Service memory and IPC | KRS kernel and the current process | A replacement gets zeroed private memory and new rights. No restored session |
| Logs, observations and verdict | Trusted host runner with a private evidence directory | Keep the original failure independently of the candidate build, retry and snapshot |

[Linux Btrfs](https://btrfs.readthedocs.io/en/latest/Introduction.html)
can store a QEMU image. The guest sees the device and image format chosen
for that VM. Its bootloader can load KRS without the kernel knowing how to
parse the host filesystem. A native guest would need its own block and
filesystem support or a separately designed storage service. A cloud
volume alone supplies neither. Keep guest mounts, shared host paths and
block drivers out of B1 through E1.

## Host snapshots

- A Btrfs [snapshot](https://btrfs.readthedocs.io/en/latest/Subvolumes.html)
  starts at a **subvolume**. A normal checkout directory cannot be
  snapshotted on its own. Never snapshot a wider home directory to capture
  one task. Use a scoped copy if the workspace has no dedicated subvolume.
- If a dedicated subvolume exists, finish pending writes and capture a
  read-only baseline. Give the task a separate writable copy. Record the
  revision and actual input digest including relevant untracked files.
  Nested subvolumes are excluded. Inventory them explicitly. Keep unrelated
  files, credentials, caches and the evidence root outside the copy.
- Snapshots initially share extents. They help undo a bad edit and share
  the fate of damaged blocks. Keep an independent protected backup of
  important evidence under local control and test restore. Snapshots cannot
  undo calls to external systems or revoke a credential.
- Check [data and metadata profiles](https://btrfs.readthedocs.io/en/latest/mkfs.btrfs.html)
  separately. `single` data has one copy even with `DUP` metadata.
  [Scrub](https://btrfs.readthedocs.io/en/latest/Scrub.html) needs a verified
  good replica to repair damage. Keep checksumming enabled for evidence.
  Disabling copy-on-write with `NOCOW` also disables data checksums. A
  checksum cannot establish who produced a record.
- Bound bytes, file count, retained attempts and lifetime per task. Reserve
  room for failure records and metadata. Check admission again under
  pressure. Shared extents complicate [quota accounting](https://btrfs.readthedocs.io/en/latest/btrfs-quota.html).
  Enforce write limits at the runner as well. Never let a guest or agent
  mount an image, manage snapshots or supply a [receive stream](https://btrfs.readthedocs.io/en/latest/btrfs-receive.html).

### Measuring workspace turnaround

The December 2026 local review found a regular checkout directory on
Btrfs. Use a scoped copy for this layout. A future operator can create
a dedicated disposable subvolume from approved inputs if the copy cost
justifies it. Limit any comparison to test-owned data.

Measure preparation, first write, build, [durable evidence publication](#keeping-the-original-failure)
and cleanup separately. Compare a scoped copy with a dedicated subvolume
snapshot under repeated edit and discard cycles. Use the same inputs,
cache policy, changes, verification and retained evidence. Include a case
with many small files and one that changes a large artifact.

[Btrfs subvolume deletion](https://btrfs.readthedocs.io/en/latest/btrfs-subvolume.html)
can return before transaction commit and background cleanup. Time both
directory disappearance and completed deletion of the specific test
subvolume. Record remaining space and pending work before the next trial.
Shared blocks may still be in use. Reject a sustained rate that consumes
free space or builds a cleanup backlog without bound. After a simulated
crash, quarantine any reappearing workspace. Never restore its authority.

Count these costs in [time to verified repair](agent-debugging.md#measuring-time-to-a-verified-fix)
when they are required before the result. Report deferred cleanup and
throughput separately. The [in-memory guest tests](performance.md)
cannot establish host workspace speed.

## Keeping the original failure

Use a runner-owned evidence root outside both the editable tree and
Cargo's [disposable target directory](https://doc.rust-lang.org/cargo/commands/cargo-clean.html).
Only the collector writes it. Grant scoped read access through the
diagnostic interface. A path convention alone cannot stop another process
with the same write permissions.

On Linux, publish each [attempt](agent-debugging.md#result-contract) in four steps.

1. Reserve a unique private directory. Refuse existing IDs, links and
   paths chosen by guest text. Save the initial inputs before launch.
   Sync new files and the directories that gained entries, including
   the parent of the new directory.
2. Collect bounded evidence. Drain the capture streams, check writes,
   flush and sync each required file, check close errors and sync its directory. Record
   required names, lengths and digests in the private evidence record.
   Sync that record before publication. Keep captured failure evidence
   even when a later step fails.
3. Write a temporary summary in the same directory, sync it and publish
   `summary.json` last by [atomic rename](https://man7.org/linux/man-pages/man2/rename.2.html)
   without overwriting an existing result. [Sync the containing directory](https://man7.org/linux/man-pages/man2/fsync.2.html)
   before acknowledging durable completion. Readers use the collector's
   final result. A visible filename alone cannot establish a pass.
4. After interruption, revalidate the input identity, required files and
   hashes and recompute the verdict from the saved observations. Keep
   recovered records distinguishable from acknowledged runs. Treat lost
   evidence or an uncertain publication as incomplete unless a violation
   is established. Never promote an unconfirmed attempt to a measured pass.

Use the same contract on another host filesystem only after checking its
durability semantics. The planned single-writer design assumes a trusted
host, working flushes and controlled access. It makes no claim against a
compromised runner or underlying device that ignores flushes.

| Planned exercise | Required result |
| --- | --- |
| Clean the build tree, discard the candidate or restore its baseline | Original run and diff remain readable. Rerun creates a different ID |
| Interrupt capture, fail a write or exhaust capacity before finalization | Preserve the confirmed failure if known. Otherwise report incomplete. A missing summary never passes |
| Lose power between rename and directory sync in a disposable test VM | Recover only self-consistent evidence. Report any uncertainty. Do not infer durability from a process-kill test |
| Remove or change one required event file after capture | Detect the mismatch before interpreting a summary. Exclude it from timing comparisons |
| Lose the entire workspace device | Restore a selected attempt from an independent copy and verify its inputs and verdict |

## When to revisit guest storage

First name an operation that must survive **guest reboot**. A stateless
Echo restart does not meet that test. For a future read-only asset bundle,
compare bounded boot modules with an existing image reader in an isolated
process. For mutable state, first compare a narrow service that owns
records on an existing filesystem with a native driver and a userspace
filesystem service. Give clients object-specific access and quotas. Keep
raw device access and filesystem parsing outside the kernel policy library.

A useful first case is a committed task result whose reply was lost.
Specify a stable operation identity, the commit point, who can query it
and how a retry avoids a duplicate effect. With only `PeerDied`, the
[outcome is unknown](agent-security.md#when-a-tool-stops-responding).
A filesystem snapshot alone cannot answer that question.

Consider a new disk format only if a measured requirement cannot be met
with existing formats or services. Compare crash recovery, time to inspect
a failed task, storage overhead, permission isolation and the unsafe code
needed. Require a recovery specification, compatibility plan, repair tools
and power-loss tests before trusting it with the only copy of any data.

## Research basis

- Bacik, [Btrfs](https://www.usenix.org/legacy/publications/login/2012-02/openpdfs/Bacik.pdf),
  2012, “Snapshotting”, and the [current design notes](https://btrfs.readthedocs.io/en/stable/dev/dev-btrfs-design.html)
  explain shared trees and reference accounting. The current manuals above
  govern operational assumptions.
- Pillai et al., [All File Systems Are Not Created Equal](https://www.usenix.org/system/files/conference/osdi14/osdi14-paper-pillai.pdf),
  OSDI 2014, found different persistence behavior across configurations.
  Check the application's whole publication sequence on each supported host.
- Mohan et al., [Finding Crash-Consistency Bugs with Bounded Black-Box Crash Testing](https://www.usenix.org/system/files/osdi18-mohan.pdf),
  OSDI 2018, motivate small workloads around persistence points. Test
  interrupted writes, publication and recovery separately.
- Chen et al., [FSCQ](https://pdos.csail.mit.edu/6.828/2018/readings/fscq-sosp15.pdf),
  SOSP 2015, model what a crash may leave behind and what recovery must
  restore. This is the specification burden of a new filesystem even
  when its implementation language is memory safe.
