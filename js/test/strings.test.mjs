// String columns read the same plain and as dictionaries, whatever their
// text, however many distinct values, and across many wasm calls
// (plan 0008 S1-S3): each value compared with what was written.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

process.env.DTA_TEST_BLOCK_ROWS = "7919";
const require = createRequire(import.meta.url);
const { openDta, writeDta } = require("../dist/index.js");

let seed = 5;
const rnd = (n) => ((seed = (seed * 1103515245 + 12345) % 2 ** 31), seed % n);
const pool = ["", "a", "plain", "é", "naïve café", "€100", "😀", "a😀b", "﻿", "﻿lead", "x﻿", "日本語", "Ω"];
const ROWS = 150_000;
const long = (text) => `${text}${"-".repeat(64)}`;

const columns = {
  // Few distinct values: stays a dictionary.
  few: Array.from({ length: ROWS }, () => pool[rnd(pool.length)]),
  // All distinct: gives the dictionary up after 65,536 rows.
  distinct: Array.from({ length: ROWS }, (_, i) => `${pool[i % pool.length]}#${i}`),
  // Repeats, then turns distinct mid-read: gives up partway.
  late: Array.from({ length: ROWS }, (_, i) => (i < 30_000 ? pool[i % 3] : `v${i}é`)),
  // strL with text and binary rows: never a dictionary.
  mixed: Array.from({ length: ROWS }, (_, i) => (i % 97 === 5 ? Uint8Array.of(0, 255, i & 255) : pool[rnd(pool.length)])),
  // strL: rows repeating a strL of 64 bytes or more come by its id,
  // without its bytes, and keep their values when the column gives its
  // dictionary up: at a binary row in the first call (repeats of rows in
  // that call), turning distinct in a later one, or at a binary row long
  // after the repeats began (repeats of rows in earlier calls).
  fewL: Array.from({ length: ROWS }, (_, i) => (i % 5 === 0 ? "long ".repeat(400) : pool[rnd(pool.length)])),
  mixedL: Array.from({ length: ROWS }, (_, i) => (i % 97 === 5 ? Uint8Array.of(0, 255, i & 255) : long(pool[rnd(pool.length)]))),
  lateL: Array.from({ length: ROWS }, (_, i) => (i < 30_000 ? (i % 7 === 0 ? "long ".repeat(400) : pool[i % 3]) : `v${i}é`)),
  binaryLateL: Array.from({ length: ROWS }, (_, i) => (i === 100_000 ? Uint8Array.of(9, 0, 9) : long(pool[i % pool.length]))),
};
const shared = Uint8Array.of(7, 0, 7);
// Binary strLs that repeat (one record), among long text that repeats.
columns.binaryRepeatL = Array.from({ length: ROWS }, (_, i) => (i % 3 === 0 ? shared : long(pool[i % pool.length])));
const strLs = ["fewL", "mixedL", "lateL", "binaryLateL", "binaryRepeatL"];

const bytes = writeDta({
  variables: [
    { name: "few", values: columns.few },
    { name: "distinct", values: columns.distinct },
    { name: "late", values: columns.late },
    { name: "mixed", type: "strL", values: columns.mixed },
    ...strLs.map((name) => ({ name, type: "strL", values: columns[name] })),
  ],
});

function expand(column) {
  if (column.kind === "dictionary") return Array.from(column.codes, (c) => column.values[c]);
  return column.values;
}

function same(actual, expected, name) {
  assert.equal(actual.length, expected.length, name);
  for (let i = 0; i < expected.length; i++) {
    const e = expected[i];
    if (e instanceof Uint8Array) assert.deepEqual(actual[i], e, `${name} row ${i}`);
    else if (actual[i] !== e) assert.fail(`${name} row ${i}: ${JSON.stringify(actual[i])} !== ${JSON.stringify(e)}`);
  }
}

for (const strings of ["plain", "dictionary"]) {
  test(`every value reads back (${strings})`, () => {
    const r = openDta(bytes);
    const read = r.readColumns(["few", "distinct", "late", "mixed"], { strings });
    for (const [k, name] of ["few", "distinct", "late", "mixed"].entries()) same(expand(read[k]), columns[name], name);
    const strl = r.readColumns(strLs, { strings });
    for (const [k, name] of strLs.entries()) same(expand(strl[k]), columns[name], name);
    // Each binary row its own bytes, not one array shared.
    const repeats = expand(strl[strLs.indexOf("binaryRepeatL")]);
    assert.notEqual(repeats[0], repeats[3]);
    if (strings === "dictionary") {
      assert.deepEqual(strl.map((c) => c.kind), ["dictionary", "string", "string", "string", "string"]);
      assert.deepEqual(strl[0].values, [...new Set(columns.fewL)]);
      assert.deepEqual(read.map((c) => c.kind), ["dictionary", "string", "string", "string"]);
      // Distinct values in order of first appearance.
      assert.deepEqual(read[0].values, [...new Set(columns.few)]);
    }
    r.close();
  });
}

test("ranges read the same as slices of the whole", () => {
  const r = openDta(bytes);
  for (const [start, count] of [[0, 1], [70_000, 20_000], [65_530, 30], [ROWS - 5, 5]]) {
    for (const strings of ["plain", "dictionary"]) {
      const [few, late] = r.readColumns(["few", "late"], { start, count, strings });
      same(expand(few), columns.few.slice(start, start + count), `few ${start}`);
      same(expand(late), columns.late.slice(start, start + count), `late ${start}`);
      const strl = r.readColumns(strLs, { start, count, strings });
      for (const [k, name] of strLs.entries()) same(expand(strl[k]), columns[name].slice(start, start + count), `${name} ${start}`);
    }
  }
  r.close();
});
