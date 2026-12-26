# From reviewed inputs to a trusted image

[Boot contract](boot.md) · [Agent access](agent-security.md) · [Manifest](plugin-manifest.md) · [Cloud guests](cloud.md)

**The local experiment trusts its builder, boot image and test kernel.**
A digest identifies a sequence of bytes. It cannot say who authorized
the build, which rights those bytes may receive or whether the release is
still allowed. These questions have different owners.

## Local research builds

1. **Operator** selects a reviewed recipe, input inventory, policy, test
   profile and evaluator. Include untracked inputs deliberately. Record
   the compiler, target, linker, feature set, dependency resolution, boot
   assets, build scripts, procedural macros and effective flags. Exclude
   host configuration and secrets. Require a clean build from that inventory.
2. **Isolated builder** gets read-only inputs and private outputs. Keep
   credentials, host controls, shared writable caches and network out.
   [Cargo's frozen mode](https://doc.rust-lang.org/cargo/commands/cargo-build.html)
   combines dependency locking and offline resolution. Build scripts
   still execute. Enforce isolation outside Cargo. A missing dependency
   makes setup incomplete.
3. **Independent verifier** checks the artifact actually selected for
   launch against the approved inventory. Bind the kernel, supervisor,
   every role, module order, launch records and configuration to the same
   reviewed image. Test two valid images with the same role names and
   different contents. A swapped module must fail even with valid lengths
   and a valid manifest. Prevent a writable path from changing between
   verification and use.
4. **Evaluator** captures observations with its own expected results and
   trial plan. Keep its version and the actual image digest. A candidate
   kernel controls guest serial output. An independent evaluator can
   reject a malformed trace but cannot prove that a well-formed trace
   describes the real page tables. Require separate behavioral tests and
   trusted instrumentation. A malicious kernel remains outside this study.

Rebuild from the same declared inputs in two clean environments, including
one without a prior cache. Compare each declared artifact byte for byte.
If results differ, locate the first differing component. Keep both results
and report which artifacts are reproducible under the [standard definition](https://reproducible-builds.org/docs/definition/).
Run-to-run IDs and writable firmware state stay outside the image.
Replaying a test and reproducing a binary are separate checks.

Use [SLSA build isolation](https://slsa.dev/spec/v1.2/build-requirements)
and [artifact verification](https://slsa.dev/spec/v1.2/verifying-artifacts)
as review references. Check builder identity, subject digest, build type,
parameters and approved source independently of what the candidate claims.
KRS makes no SLSA level claim.

## UEFI boot policy to evaluate

The [Limine 12.12.0 guide](https://github.com/Limine-Bootloader/Limine/blob/v12.12.0/USAGE.md)
documents a significant condition. A signed executable can start with
firmware Secure Boot enabled even when Limine has no enrolled configuration
checksum. In that case its additional configuration and file checks are
inactive. Treat this as a version-specific finding. Recheck the exact
release selected for the experiment.

For a future protected image, bind the approved configuration into the
loader before signing the final executable. Require an active firmware
policy, the enrolled configuration digest and integrity checks on all
kernel and module paths. Include the supervisor and launch policy.
Forbid unapproved fallback entries. Separate development and release
trust. Never provide signing keys to the worker that proposes a patch.

| Change in an offline test image | Required evidence |
| --- | --- |
| Signed loader without configuration enrollment | Release verifier rejects the image even if firmware accepts the loader |
| Change the configuration or remove a required module hash | Rejection before any user service starts. Attribute it to the correct layer |
| Substitute another valid binary under the same module name | File verification fails before launch |
| Include a fault trigger, debug-exit device dependency or test reporting grant in a deployment profile | Reject the profile before release |
| Mint an image from an unauthorized recipe that happens to pass the tests | Reject release authorization independently of the test verdict |

Measured boot records evidence. In this Limine release, measurement
requires firmware TPM support and an active measurement policy. PCR 8
covers command line and path information. PCR 9 includes configuration,
kernel and module contents. A matching path measurement alone cannot
identify the executable. For future remote attestation propose a
[fresh challenge](https://www.rfc-editor.org/rfc/rfc9334.html#section-10),
a trusted verifier and a policy for accepted measurements.
Do not assume a hosted VM's boot measurements describe its nested guest.

## Updates and recovery

Before accepting externally distributed images, name the trust root,
release approvers, allowed platforms, trusted time source, minimum accepted
version and recovery owner. Use a maintained implementation of an established
update framework. Keep the last accepted security state outside the rollback
domain of the candidate disk. A restored disk containing both an old image
and its old version policy cannot independently detect a rollback.

Test an expired update, a revoked signer, mixed releases, interrupted
installation and restoration of an old disk. Recover only to a still-approved
version. If no approved recovery image exists, stop in a restricted recovery
state. Revoke task credentials and issue fresh grants after recovery.
An automatic fallback must never quietly re-enable a revoked release.

Samuel et al., [Survivable Key Compromise in Software Update Systems](https://theupdateframework.github.io/papers/survivable-key-compromise-ccs2010.pdf),
§6, motivate splitting responsibilities. [The Update Framework](https://theupdateframework.github.io/specification/v1.0.37/),
§5, specifies version and expiry checks for update metadata. The platform
firmware guidance in [NIST SP 800-193](https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800-193.pdf),
§4, distinguishes protection, detection and recovery. KRS must separately
define its own release and recovery policy. None of these deployment
mechanisms is required to run the first trusted local B1 test.
