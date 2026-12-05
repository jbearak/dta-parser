// Crafted files whose header fields are consistent but whose contents
// would make a read do far more work than the file's size justifies
// (crates/dta/tests/malformed.rs has more, for the core).
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const { openDta, writeDta } = require("../dist/index.js");

const find = (hay, needle) => {
  const at = Buffer.from(hay).indexOf(Buffer.from(needle));
  assert.ok(at >= 0);
  return at;
};

test("a file of no variables claiming 2^46 rows reads no columns at once", () => {
  // Rows of no variables take no bytes, so nothing in the file bounds
  // their count. Read a block of rows at a time, this took about 2^26
  // module calls.
  const bytes = writeDta({ variables: [] });
  const order = Buffer.from(bytes.subarray(find(bytes, "<byteorder>") + 11, find(bytes, "</byteorder>"))).toString();
  new DataView(bytes.buffer, bytes.byteOffset).setBigUint64(find(bytes, "<N>") + 3, 1n << 46n, order === "LSF");
  const r = openDta(bytes);
  assert.equal(r.info.nobs, 2 ** 46);
  const t0 = performance.now();
  assert.deepEqual(r.readColumns([]), []);
  assert.deepEqual(r.readRowsAt([0, 2 ** 46 - 1], []), [[], []]);
  const ms = performance.now() - t0;
  assert.ok(ms < 2000, `reading no columns took ${ms} ms`);
});
