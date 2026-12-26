# Contributing to KRS

Begin with the [roadmap](docs/roadmap.md). A useful design contribution
identifies a failure the current proposal misses, gives a small example
and explains how a test would detect it.

## Where changes belong

- Keep project status and navigation in the [README](README.md).
- Review [execution order and authority limits](docs/security-architecture.md) when a change affects startup or restart.
- Put boot inputs and VM verdicts in the [boot contract](docs/boot.md).
- Put process boundaries and permissions in [architecture](docs/architecture.md).
- Put package ownership and dependencies in [layout](docs/layout.md).
- Keep syscall assignments in the [ABI](docs/syscall-abi.md) and launch
  policy fields in the [manifest](docs/plugin-manifest.md). Link changes
  in authority to a negative test in the [threat model](docs/threat-model.md).
- Put restart inputs and verdicts in [recovery](docs/recovery.md).
- Keep Linux comparisons, workloads and claim criteria in the
  [performance plan](docs/performance.md). Record who can approve and
  verify an image in [image trust](docs/image-trust.md).
- Keep each scenario ID stable. Use a milestone, a hyphen and an uppercase
  name, with optional digits. Put security cases in the first column of
  the threat matrix and start other definitions with a bold ID in the
  roadmap. Add one [diagnostic route](docs/agent-debugging.md#find-the-first-relevant-file)
  per ID. Use variants for different inputs to the same rule.
- Record sources, alternatives and limitations in [research](docs/research.md).

## Review checklist

- Can a reader identify the affected milestone and reproduce the failure?
- What happens if a caller supplies an invalid handle, times out or dies?
- For unsafe code, which mapping, lifetime, alignment and concurrency
  assumptions make each operation valid? Who maintains them? Check the
  [allowed locations and failure tests](docs/memory-safety.md#where-unsafe-operations-may-live)
  and ask how interrupted operations and skipped cleanup affect frame reuse.
- Could a proposed speedup come from work left out of the timer, a weaker
  baseline, extra resources, missing evidence or different protections?
- Can task-controlled inputs change which bytes run, what a tool may
  disclose, what counts as success or whether an action is repeated?
- Does the change distinguish predictions, synthetic examples and observations?
- Have you run the [local checks](#documentation-checks) and reviewed new files for
  credentials, private filesystem paths and personal contact details?

For a design-only change, report the checks you ran and what still needs
a bootable kernel. Include a small failing case when changing test criteria.

## Kernel tests

Run `cargo test --locked` for the host suite or
`cargo test --locked --test memory_map` for B1 memory accounting.
The [map tests](kernel/tests/memory_map.rs) compare the public API with
a page-by-page scan over small fixtures. Add a failing input and a nearby
valid case before changing a rule. Keep hardware access in the guest adapter.

For coverage, install the tools once from the checkout root.

```console
rustup component add llvm-tools
cargo install cargo-llvm-cov --version 0.9.4 --locked
```

Run `cargo coverage` to require 100% of instrumented host lines, functions
and regions. Use `cargo llvm-cov --locked --show-missing-lines` to investigate
a miss. These metrics do not measure branch coverage or guest behavior.
Run the [guest build and ELF checks](AGENTS.md#checks-available-now) separately.

## Documentation checks

Run from the repository root with Git and Python 3.11 or newer (for
`tomllib`). This checks simple relative Markdown links and heading anchors
in tracked and new non-ignored files, scenario routing, the example failure,
Echo's example against the role table and the synthetic timing arithmetic.
Review external URLs separately. Use unique plain-text headings.
These consistency checks do not exercise a manifest compiler, runner or
kernel.

```sh
set -e
git diff --check HEAD
python3 -I - <<'PY'
from pathlib import Path
import json
import re
import subprocess
import tomllib

root = Path.cwd().resolve()
fence = chr(96) * 3

def read(path):
    if not path.resolve().is_relative_to(root) or not path.is_file() or path.is_symlink():
        raise SystemExit(f"Expected a regular file inside the checkout: {path}")
    return path.read_text(encoding="utf-8")

def prose(text):
    return re.sub(rf"^{fence}.*?^{fence}$", "", text, flags=re.M | re.S)

def rows(text, title):
    table = text.split(f"| {title} |", 1)[1].split("\n\n", 1)[0]
    return [[cell.strip() for cell in line.strip("|").split("|")]
            for line in table.splitlines()[2:]]

files = subprocess.check_output([
    "git", "ls-files", "-co", "--exclude-standard", "-z", "--", "*.md"
]).decode().split("\0")
docs = []
for name in filter(None, files):
    path = Path(name)
    if not path.exists() and not path.is_symlink():
        continue  # an unstaged deletion
    body = read(path)
    if not body.endswith("\n") or any(s.rstrip() != s for s in body.splitlines()):
        raise SystemExit(f"{path} has whitespace issues")
    docs.append(prose(body))
    for target in re.findall(r"\]\(([^)]+)\)", docs[-1]):
        if target.startswith("https://"):
            continue
        dest, _, anchor = target.partition("#")
        linked = path.parent / dest if dest else path
        text = read(linked)
        if anchor:
            headings = re.findall(r"^#{1,6} (.+)$", prose(text), re.M)
            slugs = [re.sub(r"[^a-z0-9 -]", "", h.lower()).replace(" ", "-")
                     for h in headings]
            if slugs.count(anchor) != 1:
                raise SystemExit(f"{path} has unresolved anchor {target}")

guide = read(Path("docs/agent-debugging.md"))
matrix = read(Path("docs/threat-model.md"))
plan = read(Path("docs/roadmap.md"))
ids = [row[0] for row in rows(matrix, "ID")]
ids += re.findall(r"^\*\*([^\s*]+-[^\s*]+)\*\*", prose(plan), re.M)
routes = [s.strip() for row in rows(guide, "Scenario IDs") for s in row[0].split(",")]
pattern = r"[BUIRE]1-[A-Z][A-Z0-9]*"
mentioned = set(re.findall(rf"\b{pattern}\b", "\n".join(docs)))
if (not ids or any(not re.fullmatch(pattern, s) for s in ids)
        or sorted(ids) != sorted(routes) or len(ids) != len(set(ids))
        or mentioned - set(ids)):
    raise SystemExit("Check scenario definitions, route columns and references")

abi = read(Path("docs/syscall-abi.md"))
codes = rows(abi, "Value")
numbers = [int(n) for n, name, meaning in codes]
names = [name.strip("`") for n, name, meaning in codes]
if len(set(numbers)) != len(codes) or len(set(names)) != len(codes):
    raise SystemExit("Duplicate ABI status name or number")
sample = json.loads(guide.split(f"{fence}json\n")[1].split(fence)[0])
error = sample["first_violation"]
if (sample["scenario"] != "I1-REPLY" or sample["scenario"] not in ids
        or type(sample["schema"]) is not int or sample["schema"] != 1
        or not re.fullmatch(r"[A-Za-z0-9_-]{1,64}", sample.get("run_id", ""))
        or sample["layer"] != "guest" or sample["variant"] != "late-after-timeout"
        or sample["observation"] != "expired-reply-accepted"
        or sample["verdict"] != "failed" or sample["incomplete_reason"] is not None
        or error["rule"] != "expired-reply-rejected"
        or type(error["seq"]) is not int or error["seq"] < 1
        or sample["evidence"] != ["inputs.json", "events.jsonl"]
        or error["expected"] != "StaleHandle" or error["observed"] != "Ok"
        or not {error["expected"], error["observed"]} <= set(names)):
    raise SystemExit("Check the synthetic failure against the ABI and result contract")

manifest = read(Path("docs/plugin-manifest.md"))
echo = tomllib.loads(manifest.split(f"{fence}toml\n")[1].split(fence)[0])
roles = rows(manifest, "Role")
policy = {role.strip("`"): (int(count), int(ms)) for role, count, ms, *_ in roles}
limits = echo["limits"]
if (len(roles) != 3 or policy != {"echo": (1, 100), "probe": (0, 0), "heartbeat": (0, 0)}
        or set(echo) != {"schema", "abi", "name", "image", "limits", "restart"}
        or echo["name"] != "echo" or echo["image"] != "echo"
        or echo["restart"] != dict(zip(["max_restarts", "ready_timeout_ms"], policy["echo"]))
        or any(type(n) is not int or n <= 0 for n in
               [echo["schema"], echo["abi"], *echo["restart"].values(), *limits.values()])
        or echo["schema"] != 1 or echo["abi"] != 1
        or set(limits) != {"private_pages", "handles", "queue_depth"}
        or limits["handles"] < 2):
    raise SystemExit("Check the Echo example against the role policy")

timing = read(Path("docs/recovery.md")).split("## Synthetic timing check")[1]
timing = timing.split("## Report and verdict")[0]

def row(name):
    matches = [s for s in timing.splitlines() if s.startswith(f"| {name} |")]
    if len(matches) != 1:
        raise SystemExit(f"Expected one timing row for {name}")
    return [v.strip() for v in matches[0].split("|")[2:-1]]

start, dash1, dash2, ctl_reply, end = row("Control")
a, b, c, fault_reply, d = map(int, row("Fault"))
ctl = int(end) - int(start)
expected = {"Restart time": c-b, "Observed recovery": d-b,
            "Fault interruption": d-a, "Control interruption": ctl,
            "Paired difference": d-a-ctl}
if ([dash1, dash2] != ["—", "—"] or not 0 <= a <= b <= c <= fault_reply <= d
        or not 0 <= int(start) <= int(ctl_reply) <= int(end)
        or any(list(map(int, row(key))) != [value] for key, value in expected.items())):
    raise SystemExit("Check the synthetic recovery arithmetic")
print(f"Markdown, {len(ids)} scenario routes, failure, manifest and timing examples passed")
PY
```
