import { test } from "node:test";
import assert from "node:assert/strict";
import { chunks } from "./chunks.ts";

test("trocea sin perder datos ni partir pares sustitutos", () => {
  const data = "ab😀cd😀";
  for (let size = 2; size <= 9; size++) {
    const parts = chunks(data, size);
    assert.equal(parts.join(""), data);
    for (const p of parts) assert.ok(p.length <= size && !/[\ud800-\udbff]$/.test(p), JSON.stringify(p));
  }
  assert.deepEqual(chunks(""), []);
  assert.equal(chunks("😀", 1).join(""), "😀", "tamaño 1 no entra en bucle");
});
