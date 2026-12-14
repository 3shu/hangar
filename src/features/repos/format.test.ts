import { test } from "node:test";
import assert from "node:assert/strict";
import { describeStatus } from "./format.ts";

const clean = { branch: "main", upstream: "origin/main", ahead: 0, behind: 0, changed: 0, untracked: 0, conflicts: 0 };

test("describeStatus", () => {
  assert.equal(describeStatus(clean), "main · ✓");
  assert.equal(
    describeStatus({ ...clean, ahead: 1, behind: 2, changed: 3, untracked: 4, conflicts: 5 }),
    "main ↑1 ↓2 · ✎3 +4 ⚠5",
  );
  assert.equal(describeStatus({ ...clean, branch: null, untracked: 1 }), "HEAD · +1");
});
