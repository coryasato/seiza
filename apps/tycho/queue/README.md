# Queued milestones

Specs written ahead of their turn, one file per roadmap item of [`../PLAN.md`](../PLAN.md), so the plan stays short while another milestone is active. Temporary: a file leaves when its milestone opens, and this folder leaves with the last one.

Nothing here is decided or built. `PLAN.md`'s roadmap still holds each item, in its order, with a pointer to its file; the item is the plan, the file is its spec waiting.

**Each file holds:**

- **Written against:** the commit its claims about the code were read at. Everything since is unread.
- **On open:** what the opening session does besides the paste.
- **Decisions to log on open:** bullets worded and dated for `docs/DECISIONS.md`, each an owner's answer given while the spec was written. Empty when nothing was decided.
- **Handed over by …,** where an active milestone leaves the file something: what it decided or found that this spec stands on, written at its close and read first at the open.
- **The text to paste,** between the two rules: the milestone's block for `PLAN.md`'s "Active milestone", with `M<n>` where its number goes.

**Opening one** (after the last milestone closes; the `milestone` skill's steps apply as to any milestone, and these come before them):

1. Read the file, and read every claim about code that changed since "Written against" once more (`git log <commit>..HEAD -- <the paths it names>`); fix the spec where one no longer holds. The log shows only what drifted: a claim wrong when it was written shows in no diff, so also look up every backticked symbol and path, and every quoted phrase of a doc or rule, in the tree as it stands.
2. Paste the text under "Active milestone", give it the next number and the date, and add its row to "Status".
3. Move the decisions to `docs/DECISIONS.md`, do the rest of "On open", and take the item and its pointer out of the roadmap.
4. Delete the file (`git rm`); with the last one, this README too. The other queued files may cite it by its path: grep the folder for its name and point each at the milestone (`PLAN.md` while it's active, `docs/milestones.md` once closed).

The folder sits outside `docs/` on purpose: a queued spec is `PLAN.md`'s text waiting, so it names its parts and checks as `PLAN.md` does, which `check-terms` refuses in a reference doc. Nothing else may: no other file cites a queued spec's part or check, and this README, which is checked, names none.
