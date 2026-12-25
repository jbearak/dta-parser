// Previews (plan 0008 M5, Sight's D2): maxStringBytes keeps at most that
// many stored bytes of each string, cut on whole characters, and reports
// storedBytes. Of a strL it needs those bytes and the last one, reads
// across up to 16 KiB between two parts it needs, and skips more.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
// Reads are counted here, so this file loads the package anew: where every
// file's tests share a process (Bun), another file may have loaded it with
// DTA_TEST_BLOCK_ROWS set, which splits one read into many.
const { DTA_TEST_BLOCK_ROWS: blockRows } = process.env;
delete process.env.DTA_TEST_BLOCK_ROWS;
delete require.cache[require.resolve("../dist/index.js")];
const { DtaReader, openDta, writeDta } = require("../dist/index.js");
if (blockRows !== undefined) process.env.DTA_TEST_BLOCK_ROWS = blockRows;

const texts = ["", "abc", "€uro€", "😀x", "aaaaaaaaaa", "é", "﻿bom"];
const enc = new TextEncoder();
const bytes = writeDta({
  variables: [
    { name: "s", values: texts },
    { name: "l", type: "strL", values: texts },
    { name: "b", type: "strL", values: texts.map((t) => enc.encode(t)) },
  ],
});

test("every cap: values are prefixes, storedBytes is the stored length, cut exactly when longer", () => {
  const r = openDta(bytes);
  const full = r.readColumns(["s", "l", "b"]);
  for (let cap = 0; cap <= 12; cap++) {
    const cols = r.readColumns(["s", "l", "b"], { maxStringBytes: cap });
    for (const [k, col] of cols.entries()) {
      for (let i = 0; i < texts.length; i++) {
        const stored = enc.encode(texts[i]).length;
        assert.equal(col.storedBytes[i], stored, `col ${k} row ${i} cap ${cap}`);
        const v = col.values[i];
        const whole = full[k].values[i];
        if (v instanceof Uint8Array) {
          assert.deepEqual(v, whole.subarray(0, Math.min(cap, stored)));
        } else {
          assert.ok(whole.startsWith(v), `${JSON.stringify(v)} is not a prefix of ${JSON.stringify(whole)}`);
          assert.ok(enc.encode(v).length <= cap);
          assert.equal(v !== whole, stored > cap, `col ${k} row ${i} cap ${cap}`);
        }
      }
    }
  }
  r.close();
});

/**
 * A reader over `data`, its strLs found, and `cost(f)`: what `f` returns,
 * and the reads and bytes it took. Read `reads.failAt` fails.
 */
function counting(data) {
  const reads = { count: 0, bytes: 0, failAt: 0 };
  const reader = new DtaReader((into, offset) => {
    if (++reads.count === reads.failAt) throw new Error("the disk went away");
    reads.bytes += into.length;
    into.set(data.subarray(offset, offset + into.length));
  }, data.length);
  reader.strlIndex();
  const cost = (f) => {
    const { count, bytes } = reads;
    const value = f();
    return { value, count: reads.count - count, bytes: reads.bytes - bytes };
  };
  return { reader, reads, cost };
}
const strls = (values) => writeDta({ variables: [{ name: "l", type: "strL", values }] });
const lengths = (values) => values.map((v) => enc.encode(v).length);

test("a capped read of a 64 MiB strL reads what it shows and the last byte", () => {
  const { reader, cost } = counting(strls(["x".repeat(64 << 20)]));
  const { value, bytes } = cost(() => reader.readColumns(["l"], { maxStringBytes: 100 })[0]);
  assert.equal(value.values[0], "x".repeat(100));
  assert.equal(value.storedBytes[0], 64 << 20);
  // The row's 8-byte reference is the rest.
  assert.equal(bytes, 8 + 100 + 1);
  reader.close();
});

test("previews of a page, or of a column, share reads", () => {
  const texts = Array.from({ length: 2000 }, (_, i) => `row ${i} ${"é".repeat(40 * (i % 50))}`);
  const { reader, cost } = counting(strls(texts));
  const page = cost(() => reader.readColumns(["l"], { start: 1000, count: 100, maxStringBytes: 20 })[0]);
  page.value.values.forEach((v, i) => assert.ok(v.length > 0 && texts[1000 + i].startsWith(v), `row ${1000 + i}`));
  assert.deepEqual(Array.from(page.value.storedBytes), lengths(texts.slice(1000, 1100)));
  // The rows and their strLs. Two reads for each strL came to about 200.
  assert.equal(page.count, 2);
  const column = cost(() => reader.readColumns(["l"], { maxStringBytes: 0 })[0]);
  assert.deepEqual(Array.from(column.value.storedBytes), lengths(texts));
  // The rows, and a read for each MiB of the 4 MB.
  assert.ok(column.count <= 6, `${column.count} reads`);
  reader.close();
});

test("a strL cut by more than 16 KiB is read no further than the cap, but for its last byte", () => {
  for (const [cut, bytes] of [[16383, 10 + 16383 + 1], [16385, 10 + 1]]) {
    const { reader, cost } = counting(strls(["x".repeat(10 + cut)]));
    const { value, ...took } = cost(() => reader.readColumns(["l"], { maxStringBytes: 10 })[0]);
    assert.equal(value.storedBytes[0], 10 + cut);
    assert.equal(took.bytes, 8 + bytes, `cut by ${cut}`);
    reader.close();
  }
});

test("a preview after one whose read failed gives the right values", () => {
  const texts = Array.from({ length: 40 }, (_, i) => `${i} ${"x".repeat(i % 2 ? 20000 : 300)}`);
  const { reader, reads, cost } = counting(strls(texts));
  const check = () => {
    const [l] = reader.readColumns(["l"], { maxStringBytes: 9 });
    assert.deepEqual(l.values, texts.map((v) => v.slice(0, 9)));
    assert.deepEqual(Array.from(l.storedBytes), lengths(texts));
  };
  const { count } = cost(check);
  assert.ok(count > 3, `${count} reads`);
  for (let k = 1; k <= count; k++) {
    reads.failAt = reads.count + k;
    assert.throws(() => reader.readColumns(["l"], { maxStringBytes: 9 }), (e) => e.code === "DTA_IO" && e.cause.message === "the disk went away");
    reads.failAt = 0;
    check();
  }
  reader.close();
});

test("maxStringBytes: 0 gives lengths, needing the last byte of each text strL and none of a binary one", () => {
  const { reader, cost } = counting(bytes);
  const rows = cost(() => reader.readColumns(["s"]));
  const l = cost(() => reader.readColumns(["l"], { maxStringBytes: 0 })[0]);
  assert.deepEqual(l.value.values, texts.map(() => ""));
  assert.deepEqual(Array.from(l.value.storedBytes), lengths(texts));
  // The rows, and one read that takes in every last byte.
  assert.equal(l.count, rows.count + 1);
  const b = cost(() => reader.readColumns(["b"], { maxStringBytes: 0 })[0]);
  assert.deepEqual(Array.from(b.value.storedBytes), lengths(texts));
  assert.deepEqual([b.count, b.bytes], [rows.count, rows.bytes]);
  reader.close();

  const long = counting(strls(["x".repeat(1 << 20), "y".repeat(1 << 20)]));
  const { value, ...took } = long.cost(() => long.reader.readColumns(["l"], { maxStringBytes: 0 })[0]);
  assert.deepEqual(Array.from(value.storedBytes), [1 << 20, 1 << 20]);
  assert.equal(took.bytes, 2 * 8 + 2);
  long.reader.close();
});

test("bad caps, and caps with dictionaries, are DTA_INVALID", () => {
  const r = openDta(bytes);
  for (const maxStringBytes of [-1, 1.5, 2 ** 32]) {
    assert.throws(() => r.readColumns(["s"], { maxStringBytes }), (e) => e.code === "DTA_INVALID");
  }
  assert.throws(() => r.readColumns(["s"], { maxStringBytes: 4, strings: "dictionary" }), (e) => e.code === "DTA_INVALID");
  r.close();
});
