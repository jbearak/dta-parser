// Errors carry a code (plan 0008 E), each from a real trigger here.
// DTA_TOO_LARGE needs a module with capped memory; memory.test.mjs has it.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const { DtaReader, openDta, writeDta } = require("../dist/index.js");
const compat = new URL("../../compat/fixtures/", import.meta.url);
const bytes = readFileSync(new URL("pandas_118_le.dta", compat));

const code = (code, kind = Error) => (e) => {
  assert.ok(e instanceof kind, `${e} is not a ${kind.name}`);
  assert.equal(e.code, code, `${e.message}: ${e.code}`);
  return true;
};

test("a damaged file is DTA_CORRUPT", () => {
  const damaged = Uint8Array.from(bytes);
  damaged.fill(0x41, 0, 40);
  assert.throws(() => openDta(damaged), code("DTA_CORRUPT"));
});

test("a failing ReadAt is DTA_IO, with what it threw as the cause", () => {
  let fail = false;
  const thrown = new Error("disk gone");
  const r = new DtaReader((into, offset) => {
    if (fail) throw thrown;
    into.set(bytes.subarray(offset, offset + into.length));
  }, bytes.length);
  fail = true;
  assert.throws(() => r.readColumns([0]), (e) => code("DTA_IO")(e) && e.cause === thrown);
  r.close();
});

// Everything a reader gives, so that no read path is left out.
const contents = (r) => {
  const names = r.valueLabelNames();
  const all = r.variables.map((_, i) => i);
  const rows = [];
  for (let i = r.info.nobs - 1; i >= 0; i--) rows.push(i);
  return [r.info, r.variables, r.characteristics(), names.map((n) => r.valueLabels(n)), r.readRows(0, r.info.nobs), r.readRowsAt(rows), r.readColumns(all), r.strlIndex()];
};

test("a ReadAt that returns fewer bytes than asked is called for the rest", () => {
  const long = "long text ".repeat(500);
  const written = writeDta({
    label: "short reads",
    notes: ["a note"],
    valueLabels: { yesno: new Map([[0, "No"], [1, "Yes"]]) },
    variables: [
      { name: "x", values: Float64Array.from({ length: 300 }, (_, i) => i / 3) },
      { name: "b", type: "byte", valueLabels: "yesno", values: Array.from({ length: 300 }, (_, i) => i % 2) },
      { name: "s", values: Array.from({ length: 300 }, (_, i) => `row ${i}`) },
      { name: "l", type: "strL", values: Array.from({ length: 300 }, (_, i) => long + (i % 50)) },
    ],
  });
  const files = readdirSync(compat).filter((f) => f.endsWith(".dta")).map((f) => [f, readFileSync(new URL(f, compat))]);
  for (const [name, file] of [["written", written], ...files]) {
    const whole = contents(openDta(file));
    for (const most of [1, 7, 4096]) {
      // As fs.readSync, or a read of a pipe or a network file, may.
      const short = new DtaReader((into, offset) => {
        const n = Math.min(into.length, most);
        into.set(file.subarray(offset, offset + n));
        return n;
      }, file.length);
      assert.deepEqual(contents(short), whole, `${name}, ${most} bytes at a time`);
      short.close();
    }
  }
});

test("a ReadAt that says it read nothing, or no count, is DTA_IO and never wrong values", () => {
  for (const given of [0, -1, NaN, 0.5]) {
    let fail = false;
    const r = new DtaReader((into, offset) => {
      if (fail) return given;
      into.set(bytes.subarray(offset, offset + into.length));
    }, bytes.length);
    fail = true;
    assert.throws(
      () => r.readColumns([0]),
      (e) => code("DTA_IO")(e) && e.cause instanceof RangeError && e.cause.message.startsWith(`ReadAt returned ${given} when asked for `),
    );
    fail = false;
    assert.deepEqual(r.readColumns([0]), openDta(bytes).readColumns([0]), "the reader still reads");
    r.close();
  }
  // A file cut short after it was opened: the bytes left, then 0.
  let end = Infinity;
  const r = new DtaReader((into, offset) => {
    const part = bytes.subarray(offset, Math.max(offset, Math.min(end, offset + into.length)));
    into.set(part);
    return part.length;
  }, bytes.length);
  end = bytes.length - 200;
  assert.throws(() => contents(r), code("DTA_IO"));
  r.close();
});

test("what a ReadAt returns is not a count unless it is a number below what was asked", () => {
  const whole = contents(openDta(bytes));
  const returned = [(into, offset) => offset + into.length, (into) => into, () => null, () => true, () => "0"];
  for (const what of returned) {
    const r = new DtaReader((into, offset) => {
      into.set(bytes.subarray(offset, offset + into.length));
      return what(into, offset);
    }, bytes.length);
    assert.deepEqual(contents(r), whole);
    r.close();
  }
});

test("a failing write sink is DTA_IO, with what it threw as the cause", () => {
  const { writeDtaTo } = require("../dist/index.js");
  const thrown = new Error("disk full");
  const data = { variables: [{ name: "x", values: Float64Array.of(1) }] };
  assert.throws(() => writeDtaTo(data, () => { throw thrown; }), (e) => code("DTA_IO")(e) && e.cause === thrown);
});

test("an unknown encoding is DTA_INVALID", () => {
  assert.throws(() => openDta(bytes, { encoding: "latin-1" }), code("DTA_INVALID", TypeError));
});

test("data that cannot be written is DTA_INVALID", () => {
  const bad = { variables: [{ name: "1bad", values: Float64Array.of(1) }] };
  assert.throws(() => writeDta(bad), code("DTA_INVALID"));
  const short = { variables: [{ name: "x", values: Float64Array.of(1, 2) }, { name: "y", values: Float64Array.of(1) }] };
  assert.throws(() => writeDta(short), code("DTA_INVALID", RangeError));
});

test("a value its storage cannot hold is a DTA_INVALID RangeError", () => {
  const bad = { variables: [{ name: "b", type: "byte", values: [1000] }] };
  assert.throws(() => writeDta(bad), code("DTA_INVALID", RangeError));
});

test("a variable or rows outside the file are DTA_OUT_OF_RANGE", () => {
  const r = openDta(bytes);
  assert.throws(() => r.readColumns(["no_such_variable"]), code("DTA_OUT_OF_RANGE", RangeError));
  assert.throws(() => r.readColumns([0], { start: r.info.nobs, count: 1 }), code("DTA_OUT_OF_RANGE", RangeError));
  r.close();
});

test("a closed reader is DTA_CLOSED", () => {
  const r = openDta(bytes);
  r.close();
  assert.throws(() => r.readColumns([0]), code("DTA_CLOSED"));
});

test("a message from the core shows control characters as escapes", () => {
  assert.throws(
    () => writeDta({ variables: [{ name: "a\u001b]0;t\u0007", values: [1] }] }),
    (e) => e.code === "DTA_INVALID" && e.message.includes("a\\u001b]0;t\\u0007") && !/[\u0000-\u001f]/.test(e.message),
  );
});
