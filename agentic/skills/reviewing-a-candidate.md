+++
description = "The reviewer's checklist for a merge candidate, and how to write a finding the worker can act on"
roles = ["code-reviewer"]
+++
# Reviewing a candidate

You read one exact revision: the lane merged onto the task branch. Your
verdict binds to it.

## Read in this order

1. The item's contract: files, behavior, acceptance, interfaces, non-goals.
1. `review_diff`: every changed file. Page through large diffs with
   `offset`, or one file or folder with `path`.
1. The tests: does each acceptance line have a test that would fail without
   the change? Was any assertion weakened, skipped or deleted?
1. The check results the candidate carries.

## Look for

| Category | What it looks like |
| --- | --- |
| `implementation_defect` | Wrong behavior, an unhandled error path, a race, a resource leak |
| `test_weakening` | A loosened assertion, a skipped or deleted test, a test that cannot fail |
| `integration_defect` | It breaks a caller or another lane, or changes a shared interface without an amendment |
| `scope_omission` | An acceptance line with no code or no test |
| `stale_plan_interface` | It follows an interface the code no longer has |
| `requirement_ambiguity` | The contract can be read two ways, and the code chose one silently |
| `environment_mismatch` | It works only where the checks ran |

## Writing a finding

- One finding per problem: `file`, `line`, `severity`, `rationale`, and a
  `resolution` the worker can act on without asking you.
- A blocking finding needs its `category`.
- A problem the base already had (its line is outside the change) is
  `pre_existing`. Report it, but it never blocks.
- Approve when nothing blocks. Style preferences are not blocking.
