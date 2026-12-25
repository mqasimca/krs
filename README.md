# KRS

**Kernel for Resilient Systems**

KRS is a proposed Rust microkernel for running system services as isolated userspace plugins.

The first research question is whether a supervisor can restart a failed plugin while unrelated services keep running. We plan to measure recovery time, lost requests, and the effect on other services.

## Project status

KRS is in the design phase. This repository currently contains documentation only.
