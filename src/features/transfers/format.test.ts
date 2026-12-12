import { test } from "node:test";
import assert from "node:assert/strict";
import { describeTransfer, formatBytes } from "./format.ts";

test("formatBytes", () => {
  assert.equal(formatBytes(0), "0 B");
  assert.equal(formatBytes(1023), "1023 B");
  assert.equal(formatBytes(1536), "1.5 KB");
  assert.equal(formatBytes(64 * 1024 ** 2), "64.0 MB");
  assert.equal(formatBytes(3 * 1024 ** 5), "3072.0 TB");
});

test("describeTransfer sigue el sentido de la copia", () => {
  const x = { serverId: 1, localPath: "/tmp/a", remotePath: "b" };
  assert.equal(describeTransfer({ ...x, direction: "upload" }), "/tmp/a → :b");
  assert.equal(describeTransfer({ ...x, direction: "download" }), ":b → /tmp/a");
});
