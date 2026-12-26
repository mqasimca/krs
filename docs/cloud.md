# AWS and Google Cloud feasibility

[Roadmap](roadmap.md) · [Local boot](boot.md) · [Agent access](agent-security.md) · [Storage](storage.md)

**Research only, December 2026.** KRS has no verified cloud run or native image.
Start with a local x86_64 guest. The first useful cloud experiment would
run that same guest and host evaluator on a disposable Linux VM. Direct
boot of KRS on an instance needs a separate design and evidence.

| Environment | Who starts KRS | What a successful trial could establish |
| --- | --- | --- |
| Local reference | Host runner launches QEMU | The specified guest and recovery checks passed on the recorded machine profile |
| EC2 or Compute Engine running Linux | The same runner launches QEMU inside the instance | The harness and guest work on that hosted configuration |
| Native EC2 or Compute Engine guest | Provider firmware loads a KRS boot chain from a cloud image | Only the specific image, boot mode, devices and lifecycle actually exercised |

## Reuse the local experiment first

Keep the [boot inputs](boot.md#boot-inputs), private QMP socket, serial
capture, debug exit and [paired trial](recovery.md#paired-trial) unchanged.
Run the evaluator on the Linux host. The inner guest still has no network,
shared directory, passed-through device or cloud identity.

| Provider | Preflight for an accelerated Linux host |
| --- | --- |
| [Amazon EC2](https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/amazon-ec2-nested-virtualization.html) | Check the exact type and region for `nested-virtualization` in `ProcessorInfo.SupportedFeatures`. AWS lists selected families including M8i and C8i. Enable the nested virtualization CPU option and use Linux KVM |
| [Google Compute Engine](https://docs.cloud.google.com/compute/docs/instances/nested-virtualization/overview) | Choose a supported x86 machine and zone. E2 and Arm are excluded. Check both [organization policy constraints](https://docs.cloud.google.com/compute/docs/instances/nested-virtualization/managing-constraint), then verify [nested virtualization](https://docs.cloud.google.com/compute/docs/instances/nested-virtualization/enabling) is enabled. Use Linux KVM. Do not assume virtual IOMMU passthrough |

On the selected host verify a real VM launch with the requested
accelerator. CPU flags and access to `/dev/kvm` are only preliminary checks.
An unavailable accelerator makes that case incomplete. A separately
labeled software-emulation run with a reviewed image may help diagnose
functionality. [QEMU TCG](https://www.qemu.org/docs/master/system/security.html)
does not provide a hostile-guest security boundary.

Run normal boot, reset after marker, missing monitor data and a timeout
before trying a pair. Save the host image, machine type, virtualization
layers, QEMU and accelerator versions, clock configuration, resource
limits, interruption evidence and image digest. Report each environment
separately. Never pair a local control with a cloud fault. A provider
interruption alone cannot establish a kernel failure or a successful
recovery. Retain any failure already observed.

## Native boot is a separate target

Use one narrow x86_64 profile per provider. Start with an offline review
of the firmware path, image format, CPU features, serial output, interrupt
controller, timer, reset and shutdown. A local firmware test can eliminate
a bad image before a cloud trial. A serial milestone is only a boot probe.
A supported guest also needs the profile's storage, networking, lifecycle
and security requirements.

| Question | AWS EC2 | Google Compute Engine |
| --- | --- | --- |
| How can the image get there? | [VM Import/Export](https://docs.aws.amazon.com/vm-import/latest/userguide/prerequisites.html) does not list KRS. [Registration from a snapshot](https://docs.aws.amazon.com/AWSEC2/latest/APIReference/API_RegisterImage.html) describes Linux. Confirm an eligible path for a new OS before claiming feasibility | The [manual boot disk import](https://docs.cloud.google.com/compute/docs/import/import-existing-image) describes an MBR bootloader. The [custom Shielded VM path](https://docs.cloud.google.com/compute/shielded-vm/docs/creating-shielded-images) requires UEFI, GPT and a FAT EFI system partition. Validate the chosen workflow end to end |
| What boots? | Match the AMI, guest and instance [boot modes](https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/launch-instance-boot-mode.html). Require explicit UEFI for a UEFI-only test | Verify the loader and [UEFI_COMPATIBLE feature](https://docs.cloud.google.com/compute/docs/images/create-custom). Setting the flag cannot make a legacy image boot |
| Which devices? | For the chosen Nitro profile, investigate [EBS over NVMe](https://docs.aws.amazon.com/ebs/latest/userguide/nvme-ebs-volumes.html) and [ENA networking](https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/enhanced-networking-ena.html) | Match [hardware requirements](https://docs.cloud.google.com/compute/docs/images/building-custom-os) to the series. Check Virtio-SCSI versus NVMe and Virtio-Net versus gVNIC. The Linux kernel configuration examples cannot be applied directly to KRS |
| What can be observed? | [EC2 console output](https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/troubleshoot-unreachable-instance.html) can be buffered | The ordinary [serial output view](https://docs.cloud.google.com/compute/docs/troubleshooting/viewing-serial-port-output) covers only the latest 1 MB per port on a running instance |

The local harness owns QMP, `isa-debug-exit` and the `fw_cfg` trial
selector. Do not assume the provider exposes any of them to a tenant.
Define a native observer with an attempt identity, independently recorded
image and arm, ordered boot and completion events, reset detection and a
deadline. Test a replayed marker, reboot after marker, truncated output
and operator stop. A boot marker, instance health check or later stopped
state alone cannot pass. If reset or capture continuity cannot be established,
leave that result incomplete. Keep native evidence out of the QEMU sample.

## Ambiguous provider results

Future provisioning belongs to the operator. Consider a launch accepted
by the provider just before a connection drops. Replacing a worker or
restoring a snapshot must not issue another independent launch.

- [EC2 RunInstances](https://docs.aws.amazon.com/ec2/latest/devguide/ec2-api-idempotency.html)
  distinguishes regional and zonal idempotency. A subnet can select a
  zone implicitly. The same token can launch another instance in a
  different zone under zonal semantics. Freeze the scope and parameters.
- [Compute Engine instances.insert](https://docs.cloud.google.com/compute/docs/reference/rest/v1/instances/insert)
  accepts an optional `requestId` for duplicate detection and returns an
  operation. Preserve the original project, zone, request identity and
  returned operation reference in protected operator state. Reconcile
  completion before treating a resource as created or absent.

Use a local stand-in to [test uncertain outcomes](agent-security.md#when-a-tool-stops-responding).
Require one resource after a lost acknowledgment, refusal on a changed
zone and a visible unresolved state if history is unavailable. Keep fresh
local attempt IDs separate from the provider's logical operation.

## Security conditions

- A separate operator owns provisioning and teardown. Use a dedicated
  test environment with no public ingress, deny task egress, encrypt disks,
  bound cost and lifetime, and account for retained volumes, logs and
  snapshots. Exclude production data. Keep cloud credentials and signing
  keys out of the guest, builder, agent and trial artifacts.
- For EC2 omit the workload [instance profile](https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/iam-roles-for-amazon-ec2.html)
  and [disable IMDS](https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/configuring-instance-metadata-options.html)
  when the host permits. If the host needs metadata, require IMDSv2 and
  [restrict access locally](https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/instance-metadata-limiting-access.html).
  A session token does not authorize one particular KRS task.
- For Compute Engine explicitly omit an attached [service account](https://docs.cloud.google.com/compute/docs/access/service-accounts)
  for this workload. The [metadata server](https://docs.cloud.google.com/compute/docs/metadata/overview)
  is available to processes that can reach it. [VPC firewall rules](https://docs.cloud.google.com/firewall/docs/firewalls)
  leave metadata traffic allowed. Enforce isolation on the host and in
  the task environment. Cover both address families and any proxies.
- Verify denied access using a harmless stand-in for metadata and a
  separate task. Inspect effective policies. A credential-free run
  cannot by itself demonstrate that metadata access was blocked.
- Before deployment, verify the entire chain from provider trust settings
  through bootloader, kernel, configuration and modules. Check [EC2 Secure Boot](https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/uefi-secure-boot.html)
  or the chosen [Shielded VM settings](https://docs.cloud.google.com/compute/shielded-vm/docs/shielded-vm)
  independently of UEFI mode. Verify [loader configuration enrollment](image-trust.md#uefi-boot-policy-to-evaluate).
  Reject a changed module and an unauthorized
  rollback. Demonstrate key rotation and recovery to an approved version.
  A signed loader alone leaves later inputs to be verified.
- Before enabling a device, define ownership of DMA buffers, interrupt
  routing, isolation or explicit trust in the driver, and safe reset before
  frame reuse. Keep drivers outside the kernel policy library. A userspace
  address space alone cannot contain arbitrary device writes.

The [AWS Nitro white paper](https://docs.aws.amazon.com/whitepapers/latest/security-design-of-aws-nitro-system/the-components-of-the-nitro-system.html)
separates I/O virtualization from the hypervisor. Google's
[infrastructure security white paper](https://docs.cloud.google.com/docs/security/infrastructure/design)
describes service identities alongside isolation. Both inform the boundary
here. KRS still owns guest permissions, agent actions and the evidence
used to judge a run. Recheck provider support for the exact profile before
any future external trial.
