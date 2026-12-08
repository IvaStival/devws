+++
description = "What done means for a test: tests that prove the contract, protected tests, and never weakening one to pass"
roles = ["executor", "backend-data", "frontend-ui", "api-integration", "documentation", "expert", "code-reviewer"]
+++
# Acceptance tests

A step is done when tests prove its contract, not when the checks are green.
Reviewers send back weakened tests more than almost anything else, and each
return costs a whole attempt.

## Writing them

- Start from the item's acceptance lines: one test per line at least, named
  after the behavior it proves (`a_paired_device_survives_a_restart`).
- Test what a user or a caller sees: outputs, errors, stored state. Not
  private helpers or call counts.
- Cover the failure paths the contract names: bad input, a missing
  dependency, a timeout, access denied.
- A test must fail without your change. Run it once before the fix, or
  reason it out in your report.
- Keep fixtures small and local to the test. No sleeps: wait on a condition
  with a deadline.

## Never

- Weaken an assertion, widen a tolerance, skip, mark as ignored or delete a
  test to make a check pass.
- Change a protected test: your order lists them as forbidden, and
  `checkpoint` refuses them. If you believe one is wrong, ask the leader
  (`worker action=ask`) and say why.
- Special-case the code for a test (`if cfg!(test)`, a magic value only the
  test sends).

## Before you report

- Every acceptance line has a test, and every new test passes.
- Run the order's checks (`worker action=check`). Report the evidence,
  not "tests pass".
- In your report, list each acceptance line and the test that proves it.
