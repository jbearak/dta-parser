// Crafted files whose header fields are consistent but whose contents
// would make a read do far more work than the file's size justifies
// (crates/dta/tests/malformed.rs has more, for the core).
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const { openDta, writeDta, formatValue, MISSING } = require("../dist/index.js");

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
  // An array per row would pass any heap.
  assert.throws(() => r.readRows(0, r.info.nobs), (e) => e.code === "DTA_TOO_LARGE");
  assert.deepEqual(r.readRows(0, 2), [[], []]);
  assert.throws(() => r.readRows(0, 2 ** 46 + 1), (e) => e.code === "DTA_OUT_OF_RANGE");
  r.close();
  for (const read of [() => r.readColumns([]), () => r.readRowsAt([0], []), () => r.readRows(0, 2 ** 46)]) {
    assert.throws(read, (e) => e.code === "DTA_CLOSED");
  }
});

test("a row count past 2^53 is DTA_TOO_LARGE, not rounded", () => {
  // A number holds whole numbers exactly to 2^53: 2^53 + 1 read as 2^53.
  const bytes = writeDta({ variables: [] });
  const order = Buffer.from(bytes.subarray(find(bytes, "<byteorder>") + 11, find(bytes, "</byteorder>"))).toString();
  const n = (count) => {
    new DataView(bytes.buffer, bytes.byteOffset).setBigUint64(find(bytes, "<N>") + 3, count, order === "LSF");
    return bytes;
  };
  const r = openDta(n(1n << 53n));
  assert.equal(r.info.nobs, 2 ** 53);
  // 1 + 2^53 rounds to 2^53, so a sum of start and count passed.
  assert.throws(() => r.readColumns([], { start: 1, count: 2 ** 53 }), (e) => e.code === "DTA_OUT_OF_RANGE");
  assert.throws(() => openDta(n((1n << 53n) + 1n)), (e) => e.code === "DTA_TOO_LARGE");
});

const tooLarge = (e) => {
  assert.equal(e.code, "DTA_TOO_LARGE", `${e.message} (${e.code})`);
  return true;
};

test("rows that repeat a strL too large for a dictionary share one string", () => {
  // The file holds the 17 MiB value once (strLs that repeat share a
  // record); a dictionary holds at most 16 MiB, so each row's string was
  // a copy: 40 rows held 680 MiB, and 4,096 rows of a 21 MB file would
  // pass any JavaScript heap, until such a read became DTA_TOO_LARGE.
  // Rows now take a strL met before by its id, so all share one string.
  const big = "t".repeat(17 << 20);
  const bytes = writeDta({ variables: [{ name: "l", type: "strL", values: [big, ...Array(4095).fill("x")] }] });
  // Point every row at row 0's strL.
  const data = find(bytes, "<data>") + 6;
  for (let i = 1; i < 4096; i++) bytes.copyWithin(data + 8 * i, data, data + 8);
  assert.ok(bytes.length < 18 << 20, `${bytes.length} bytes`);
  const r = openDta(bytes);
  const before = process.memoryUsage().rss;
  const [l] = r.readColumns(["l"]);
  // One string, shared: comparing each row with row 0 takes no time.
  assert.equal(l.values[0], big);
  assert.ok(l.values.every((v) => v === l.values[0]));
  const grew = process.memoryUsage().rss - before;
  assert.ok(grew < 1 << 30, `RSS grew ${grew} bytes`);
  const [preview] = r.readColumns(["l"], { maxStringBytes: 3 });
  assert.deepEqual(preview.values, Array(4096).fill("ttt"));
  r.close();
});

test("value labels sharing one long text are DTA_CORRUPT, every time they are asked for", () => {
  // Every offset points at 0 and the text has no NUL, so each of the n
  // labels would be the whole text: n times the table.
  const n = 4000;
  const labels = new Map(Array.from({ length: n }, (_, i) => [i, "abc"]));
  const bytes = writeDta({ variables: [{ name: "x", values: [1], valueLabels: "big" }], valueLabels: { big: labels } });
  // Release 118: <lbl>, length (4), name (129), padding (3), then the
  // table: count, text length, offsets, values, text.
  const offs = find(bytes, "<lbl>") + 5 + 4 + 129 + 3 + 8;
  bytes.fill(0, offs, offs + 4 * n);
  bytes.fill(0x78, offs + 8 * n, offs + 12 * n - 1);
  const r = openDta(bytes);
  const corrupt = (e) => e.code === "DTA_CORRUPT";
  assert.throws(() => r.valueLabelNames(), corrupt);
  // Not an empty list the second time.
  assert.throws(() => r.valueLabelNames(), corrupt);
  assert.throws(() => r.valueLabels("big"), corrupt);
});

test("a damaged value label on . labels nothing, as in R", () => {
  // No writer labels `.`. A table that does gave npm a label on `.`
  // while dtaparser showed none (ADR 0061).
  const labels = new Map([[1, "Yes"], [MISSING[".a"], "Skipped"]]);
  const bytes = writeDta({ variables: [{ name: "x", values: [1, MISSING["."]], valueLabels: "yn" }], valueLabels: { yn: labels } });
  const at = find(bytes.subarray(find(bytes, "<value_labels>")), Buffer.from([0xe6, 0xff, 0xff, 0x7f])) + find(bytes, "<value_labels>");
  bytes.set([0xe5, 0xff, 0xff, 0x7f], at); // .a (2147483622) becomes . (2147483621)
  const got = openDta(bytes).valueLabels("yn");
  assert.deepEqual([...got], [[1, "Yes"]]);
  assert.equal(formatValue(MISSING["."], "%8.0g", got), ".");
});

test("rows repeating one long strL read at the cost of one", () => {
  // Every row copied the strL inside the module and hashed it again:
  // 20,000 rows of a 1 MB value (a 1.2 MB file, which writeDta makes
  // from a column of one repeated text) took some 8 seconds. Rows now
  // take a strL met before by its id.
  const big = "r".repeat(1 << 20);
  const n = 20_000;
  const bytes = writeDta({ variables: [{ name: "l", type: "strL", values: [big, ...Array(n - 1).fill("x")] }] });
  const data = find(bytes, "<data>") + 6;
  for (let i = 1; i < n; i++) bytes.copyWithin(data + 8 * i, data, data + 8);
  const r = openDta(bytes);
  const t0 = performance.now();
  const [plain] = r.readColumns(["l"]);
  const [dict] = r.readColumns(["l"], { strings: "dictionary" });
  const ms = performance.now() - t0;
  assert.equal(plain.values[0], big);
  assert.ok(plain.values.every((v) => v === plain.values[0]));
  assert.deepEqual([dict.values.length, dict.codes.every((c) => c === 0)], [1, true]);
  assert.ok(ms < 2000, `${ms} ms`);
  r.close();
});

test("of two value label sets with one name, the first is used, as in R", () => {
  // writeDta refuses two sets of one name, so rename one in the file.
  const bytes = writeDta({
    variables: [{ name: "x", values: [1], valueLabels: "laa" }],
    valueLabels: { laa: new Map([[1, "first"]]), lab: new Map([[1, "second"]]) },
  });
  bytes.set(Buffer.from("laa"), find(bytes, "lab\0"));
  const r = openDta(bytes);
  assert.deepEqual(r.valueLabelNames(), ["laa"]);
  assert.equal(r.valueLabels("laa").get(1), "first");
  r.close();
});

test("a code labelled twice in one set takes its first label, as in R", () => {
  // writeDta refuses a code twice, so change the second code in the file.
  const bytes = writeDta({
    variables: [{ name: "x", values: [1], valueLabels: "s" }],
    valueLabels: { s: new Map([[1, "one"], [7, "two"]]) },
  });
  bytes.set([1, 0, 0, 0, 1, 0, 0, 0], find(bytes, Uint8Array.of(1, 0, 0, 0, 7, 0, 0, 0)));
  const r = openDta(bytes);
  assert.deepEqual([...r.valueLabels("s")], [[1, "one"]]);
  r.close();
});

test("notes are note1, note2, ... of any length; note01 is a characteristic", () => {
  // writeDta makes notes of its own, so rename characteristics in the file.
  const bytes = writeDta({
    variables: [{ name: "x", values: [1] }],
    notes: ["first"],
    characteristics: [
      { variable: "_dta", name: "zote4294967296", value: "long" },
      { variable: "_dta", name: "zote01", value: "zero-one" },
    ],
  });
  for (const name of ["note4294967296", "note01"]) bytes.set(Buffer.from(name), find(bytes, "z" + name.slice(1)));
  const r = openDta(bytes);
  assert.deepEqual(r.notes(), ["first", "long"]);
  // Written again, note01 stays a characteristic.
  const again = openDta(writeDta({ variables: [{ name: "x", values: [1] }], notes: r.notes(), characteristics: r.characteristics() }));
  assert.deepEqual(again.characteristics().filter((c) => c.name === "note01").map((c) => c.value), ["zero-one"]);
  r.close();
  again.close();
});

test("readRows needs a start and a count", () => {
  const r = openDta(writeDta({ variables: [{ name: "x", values: [1, 2] }] }));
  for (const call of [() => r.readRows(0), () => r.readRows(0, null), () => r.readRows(undefined, 1)]) {
    assert.throws(call, (e) => e.code === "DTA_INVALID");
  }
  assert.deepEqual(r.readRows(0, 2), [[1], [2]]);
  r.close();
});

test("value labels of a closed reader are DTA_CLOSED, read before or not", () => {
  const r = openDta(writeDta({ variables: [{ name: "x", values: [1], valueLabels: "s" }], valueLabels: { s: new Map([[1, "one"]]) } }));
  assert.deepEqual(r.valueLabelNames(), ["s"]);
  r.close();
  assert.throws(() => r.valueLabelNames(), (e) => e.code === "DTA_CLOSED");
  assert.throws(() => r.valueLabels("s"), (e) => e.code === "DTA_CLOSED");
});
