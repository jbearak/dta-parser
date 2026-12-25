// Sharing the strL index (plan 0008 M6, Sight's D3): readers that adopt
// another's index read the same values without scanning the strLs, and
// an index that does not fit the file is DTA_CORRUPT, on adoption or on
// reading the strLs it lists.
import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";

const require = createRequire(import.meta.url);
const { DtaReader, openDta, writeDta } = require("../dist/index.js");
const { openDtaFile } = require("../dist/node.js");

const values = Array.from({ length: 2000 }, (_, i) => (i % 7 === 0 ? Uint8Array.of(i & 255, 0) : `value ${i} ${"x".repeat(i % 50)}`));
const bytes = writeDta({ variables: [{ name: "n", values: Array.from({ length: 2000 }, (_, i) => i) }, { name: "l", type: "strL", values }] });
const corrupt = (e) => e.code === "DTA_CORRUPT";

function counting(data, options) {
  const reads = { bytes: 0 };
  const reader = new DtaReader((into, offset) => {
    reads.bytes += into.length;
    into.set(data.subarray(offset, offset + into.length));
  }, data.length, options);
  return { reader, reads };
}

test("an adopted index reads the same values without scanning the strLs", () => {
  const first = openDta(bytes);
  const index = first.strlIndex();
  const expected = first.readColumns(["l"])[0].values;
  first.close();
  const scanned = counting(bytes);
  scanned.reader.readColumns(["l"]);
  const adopted = counting(bytes, { strlIndex: index });
  assert.deepEqual(adopted.reader.readColumns(["l"])[0].values, expected);
  // The scan reads the strL section once; adopting skips it (each
  // record header is read with its payload instead).
  assert.ok(adopted.reads.bytes < scanned.reads.bytes, `${adopted.reads.bytes} >= ${scanned.reads.bytes}`);
  scanned.reader.close();
  adopted.reader.close();
});

test("every way of opening a file adopts an index, from a SharedArrayBuffer too", () => {
  const index = openDta(bytes).strlIndex();
  const shared = new Uint8Array(new SharedArrayBuffer(index.length));
  shared.set(index);
  const path = join(mkdtempSync(join(tmpdir(), "dta-index-")), "f.dta");
  writeFileSync(path, bytes);
  for (const r of [openDta(bytes, { strlIndex: shared }), openDtaFile(path, { strlIndex: index }), new DtaReader((into, o) => into.set(bytes.subarray(o, o + into.length)), bytes.length, { strlIndex: index })]) {
    assert.deepEqual(r.readColumns(["l"], { start: 1995 })[0].values, values.slice(1995));
    r.close();
  }
});

test("an index that does not fit the file is DTA_CORRUPT", () => {
  const index = openDta(bytes).strlIndex();
  const damaged = (f) => {
    const copy = index.slice();
    f(copy);
    return copy;
  };
  const view = (b) => new DataView(b.buffer, b.byteOffset, b.byteLength);
  const n = Number(view(index).getBigUint64(64, true));
  for (const bad of [
    index.subarray(0, index.length - 1), // truncated
    damaged((b) => (b[8] = 9)), // unknown version
    damaged((b) => view(b).setBigUint64(16, BigInt(bytes.length + 1), true)), // another file's length
    damaged((b) => view(b).setBigUint64(72, 2n ** 60n, true)), // keys out of order
    damaged((b) => view(b).setBigUint64(72 + n * 8, BigInt(bytes.length), true)), // offset outside the strL section
  ]) {
    assert.throws(() => openDta(bytes, { strlIndex: bad }), corrupt);
  }
});

test("an index from another file of the same size and layout is caught reading the strLs", () => {
  const swapped = [...values];
  [swapped[1], swapped[2]] = [swapped[2], swapped[1]];
  const other = writeDta({ variables: [{ name: "n", values: Array.from({ length: 2000 }, (_, i) => i) }, { name: "l", type: "strL", values: swapped }] });
  assert.equal(other.length, bytes.length);
  const r = openDta(other, { strlIndex: openDta(bytes).strlIndex() });
  assert.throws(() => r.readColumns(["l"]), corrupt);
  r.close();
});

test("a page reads only as many strLs as it needs, and strlIndex() still gives them all", () => {
  const n = 20_000;
  const long = Array.from({ length: n }, (_, i) => `${i} ${"y".repeat(200)}`);
  const site = Array.from({ length: n }, (_, i) => (i % 3 ? "" : `site ${i % 50} ${"z".repeat(80)}`));
  const data = writeDta({ variables: [{ name: "l", type: "strL", values: long }, { name: "s", type: "strL", values: site }] });
  const whole = openDta(data).strlIndex();
  const { reader, reads } = counting(data);
  reads.bytes = 0;
  for (const start of [0, 100, 5000]) {
    const [l, s] = reader.readColumns(["l", "s"], { start, count: 100 });
    assert.deepEqual([l.values, s.values], [long.slice(start, start + 100), site.slice(start, start + 100)]);
    if (start === 0) assert.ok(reads.bytes < 200_000, `${reads.bytes} bytes read of ${data.length} for 100 rows`);
  }
  // One read of several calls, whose later calls index more.
  assert.deepEqual(reader.readRowsAt([5, 6000, 5, 19_998, n - 1, 6000], ["l"]).map(([v]) => v), [5, 6000, 5, 19_998, n - 1, 6000].map((i) => long[i]));
  reader.close();
  const paged = openDta(data);
  paged.readColumns(["l"], { count: 10 });
  assert.deepEqual(paged.strlIndex(), whole);
  paged.close();
});

test("a strL listed twice is DTA_CORRUPT for the rows that need the file that far", () => {
  const data = writeDta({ variables: [{ name: "l", type: "strL", values: ["one", "two", "three", "four"] }] });
  // The third record takes the first one's observation.
  const at = Buffer.from(data.buffer, data.byteOffset, data.length).indexOf("GSO\u0001\0\0\0\u0003", 0, "latin1");
  data[at + 7] = 1;
  const r = openDta(data);
  assert.deepEqual(r.readColumns(["l"], { count: 1 })[0].values, ["one"]);
  for (const read of [() => r.readColumns(["l"], { start: 1, count: 1 }), () => r.readColumns(["l"]), () => r.strlIndex()]) assert.throws(read, corrupt);
  r.close();
});
