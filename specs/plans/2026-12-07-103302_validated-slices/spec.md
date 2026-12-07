# Spec: Validated slices: wrong small, wrong cheap

- **Date:** 07-12-2026
- **Branch:** feat/slices-plan, then one branch per phase (stacked)
- **Status:** Specified (settled in a 21-question grilling with the user)

## Context

On the Roboto team, 40 steps needed 67 extra attempts:
- about a third came from plan revisions changing contracts mid-flight;
- a quarter came from agent lifecycle;
- a third were real defects.

The team also waited 15 hours for reviews, and milestones passed their checks
without the user ever running the product. The user wants work split into
small slices that they validate, so that a wrong result is small and cheap to
fix. Grilling makes the requirements come from the user instead of the
leader's assumptions.

## Requirements

1. **Whole-system grilling at task start.** The leader and the user then build
   the slice map together: each slice's title, what the user will see, and its
   dependencies. No work starts before the user approves the map.
2. **A slice is a small milestone,** at most about 3 items.
   - A visible slice ends in a check card the user can do in 5 minutes or less:
     - **Open:** a preview link, `dev.sh` or screenshots;
     - **Do:** at most 5 steps;
     - **Expect:** what the user should see.
   - An internal slice has no card and no user wait. Checks and reviewers
     validate it.
3. **Slice start card.** When a slice is next, the user picks one of three:
   - **Grill me:** the leader asks at most 7 questions, each with a
     recommendation. Unanswered questions hold the slice.
   - **Add a note:** the note joins the slice's guidance.
   - **Go:** the leader proceeds on its recommendations, which are shown as
     assumptions on the check card.

   The slice waits for the pick.
4. **The check card appears automatically** once every item of the slice is
   accepted and the milestone passes validation.
5. **Verdicts:**
   - **Yes:** dependent slices may start.
   - **Change** (with a note): a follow-up slice is added right after, with no
     map re-approval, and nothing done is reset.
   - **No:** the slice's merges are reverted newest-first. If the revert
     conflicts, it is refused and Change is offered instead. The steps are
     reset and the start card is shown again.
6. **Pace.** Slices that depend on an unvalidated slice wait. Independent
   slices continue, with at most 2 unvalidated visible slices in flight,
   counted from the first order to the user's Yes. Silence is never a yes.
7. **Map changes.** The leader's own map changes need the user's approval. A
   slice that follows the user's Change goes in directly.
8. **Where the user answers:** the board, the devws web page and the CLI. The
   leader is told at once.
9. **Default** for new reviewed tasks. Existing tasks opt in.
10. **The report** shows, per slice, how long it waited for the user, and the
    verdicts.

## Constraints

- No loosening of isolation, reviews or milestone evidence.
- Per-slice runtime data (start choice, answers, verdicts) lives in
  `State.slices`, not in the plan. Otherwise every answer would force a plan
  revision, and every verdict would make milestone evidence stale.
- Never auto-accept, and never force a revert.

## Success Criteria

- [ ] The full walk in plan.md's Verification passes on a new task.
- [ ] `./scripts/check.sh` passes.
