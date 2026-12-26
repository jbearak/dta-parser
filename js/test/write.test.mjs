// writeDta and writeDtaFile write release 118 that reads back as written.
import { test } from "node:test";
import assert from "node:assert/strict";
import { chmodSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createRequire } from "node:module";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

import { nanPayloads } from "./engine.mjs";
const require = createRequire(import.meta.url);
const { openDta, writeDta, writeDtaTo, MISSING, missingCodes, taggedNa } = require("../dist/index.js");
const { writeDtaFile, openDtaFile } = require("../dist/node.js");

const compat = new URL("../../compat/", import.meta.url);

test("a variable named with a word Stata reserves is written, with one warning", async () => {
  const seen = [];
  const listen = (w) => seen.push(w);
  process.on("warning", listen);
  const bytes = writeDta({ variables: [{ name: "long", values: [1] }, { name: "if", values: [2] }, { name: "str10", values: [3] }, { name: "longer", values: [4] }] });
  writeDta({ variables: [{ name: "str", values: [1] }, { name: "Long", values: [2] }] });
  await new Promise((r) => setImmediate(r));
  process.off("warning", listen);
  assert.equal(seen.length, 1);
  assert.equal(seen[0].code, "DTA_RESERVED_NAME");
  assert.equal(seen[0].message, '"long", "if", "str10" are words Stata reserves; rename them before using the file in Stata');
  assert.deepEqual(openDta(bytes).variables.map((v) => v.name), ["long", "if", "str10", "longer"]);
});

test("a dataset reads back as written", () => {
  const bytes = writeDta({
    label: "Written by npm",
    notes: ["a note"],
    valueLabels: { yesno: new Map([[0, "No"], [1, "Yes"], [MISSING[".d"], "Don't know"]]) },
    variables: [
      { name: "b", type: "byte", values: [1, 0, MISSING[".d"]], valueLabels: "yesno", label: "Answer" },
      { name: "d", values: [1.5, null, MISSING[".z"]] },
      { name: "s", values: ["a", "", "café"] },
      { name: "big", values: ["x".repeat(3000), "", "x".repeat(3000)] },
    ],
  });
  const r = openDta(bytes);
  assert.equal(r.info.release, 118);
  assert.equal(r.info.label, "Written by npm");
  assert.deepEqual(r.notes(), ["a note"]);
  assert.deepEqual(
    r.variables.map((v) => [v.name, v.type, v.label, v.valueLabels]),
    [["b", "byte", "Answer", "yesno"], ["d", "double", "", ""], ["s", "str5", "", ""], ["big", "strL", "", ""]],
  );
  assert.deepEqual(r.readRows(0, 3, ["b", "d", "s"]), [
    [1, 1.5, "a"],
    [0, MISSING["."], ""],
    [MISSING[".d"], MISSING[".z"], "café"],
  ]);
  assert.equal(r.readColumns(["big"])[0].values[2].length, 3000);
  assert.equal(r.valueLabels("yesno").get(MISSING[".d"]), "Don't know");
});

test("every fixture survives readColumns, writeDta, readColumns", () => {
  for (const name of readdirSync(new URL("fixtures/", compat)).filter((f) => f.endsWith(".dta"))) {
    const r = openDta(readFileSync(new URL(`fixtures/${name}`, compat)));
    const cols = r.readColumns(r.variables.map((_, i) => i));
    const valueLabels = {};
    for (const v of r.variables) if (v.valueLabels && r.valueLabels(v.valueLabels)) valueLabels[v.valueLabels] = r.valueLabels(v.valueLabels);
    const variables = r.variables.map((v, i) => ({
      name: v.name,
      format: v.format,
      label: v.label,
      valueLabels: valueLabels[v.valueLabels] ? v.valueLabels : undefined,
      ...(cols[i].kind === "number"
        ? // Tagged NaNs in a plain array where numbers keep NaN payloads;
          // elsewhere the Float64Array (ADR 0047).
          { type: v.type, values: nanPayloads ? Array.from(cols[i].values) : cols[i].values }
        : { type: v.type === "strL" ? "strL" : undefined, values: cols[i].values }),
    }));
    const again = openDta(
      writeDta({
        label: r.info.label,
        variables,
        valueLabels,
        notes: r.notes(),
        characteristics: r.characteristics(),
        sortedBy: r.info.sortedBy,
        timestamp: r.info.timestamp,
      }),
    );
    const back = again.readColumns(again.variables.map((_, i) => i));
    assert.deepEqual(back, cols, name);
    assert.deepEqual(back.map(codes), cols.map(codes), name);
    for (const set of Object.keys(valueLabels)) assert.deepEqual(again.valueLabels(set), valueLabels[set], name);
    assert.deepEqual(
      again.variables.map((v) => [v.name, v.format, v.label, v.type.startsWith("str") ? v.type === "strL" : v.type]),
      r.variables.map((v) => [v.name, v.format, v.label, v.type.startsWith("str") ? v.type === "strL" : v.type]),
      name,
    );
    assert.equal(again.info.label, r.info.label, name);
    assert.equal(again.info.timestamp, r.info.timestamp, name);
    assert.deepEqual(again.info.sortedBy, r.info.sortedBy, name);
    assert.deepEqual(again.notes(), r.notes(), name);
    assert.deepEqual(again.characteristics(), r.characteristics(), name);
  }
});

test("number columns write back as readColumns gives them", () => {
  for (const name of readdirSync(new URL("fixtures/", compat)).filter((f) => f.endsWith(".dta"))) {
    const r = openDta(readFileSync(new URL(`fixtures/${name}`, compat)));
    const cols = r.readColumns(r.variables.map((_, i) => i));
    const variables = r.variables.map((v, i) =>
      cols[i].kind === "number"
        ? { name: v.name, type: v.type, values: cols[i].values }
        : { name: v.name, type: v.type === "strL" ? "strL" : undefined, values: cols[i].values },
    );
    const again = openDta(writeDta({ variables }));
    const back = again.readColumns(again.variables.map((_, i) => i));
    assert.deepEqual(back, cols, name);
    assert.deepEqual(back.map(codes), cols.map(codes), name);
  }
});

/** Each number's missing code, from its bytes (deepEqual counts every NaN as equal, whatever its tag). */
function codes(column) {
  return column.kind === "number" ? Array.from(missingCodes(column)) : null;
}

/** A file with every kind of metadata and a strL column holding binary values. */
function withEverything() {
  return writeDta({
    timestamp: "05 Mar 2024 09:07",
    notes: ["first", "second"],
    characteristics: [
      { variable: "_dta", name: "origin", value: "test" },
      { variable: "a", name: "unit", value: "kg" },
      { variable: "gone", name: "x", value: "dropped: no such variable" },
      { variable: "_dta", name: "note1", value: "dropped: notes come from notes" },
    ],
    sortedBy: ["a", "b"],
    variables: [
      { name: "a", type: "byte", values: [1, 1, 2] },
      { name: "b", type: "byte", values: [1, 2, 1] },
      { name: "blob", values: [new Uint8Array([0, 1, 2, 255]), "text", new Uint8Array()] },
      { name: "short", type: "strL", values: ["x", "", "z"] },
    ],
  });
}

test("timestamp, notes, characteristics, sort order and binary strLs read back", () => {
  const r = openDta(withEverything());
  assert.equal(r.info.timestamp, "05 Mar 2024 09:07");
  assert.deepEqual(r.info.sortedBy, ["a", "b"]);
  assert.deepEqual(r.notes(), ["first", "second"]);
  assert.deepEqual(
    r.characteristics().filter((c) => !c.name.startsWith("note")),
    [{ variable: "_dta", name: "origin", value: "test" }, { variable: "a", name: "unit", value: "kg" }],
  );
  assert.deepEqual(r.variables.map((v) => v.type), ["byte", "byte", "strL", "strL"]);
  const [blob, short] = r.readColumns(["blob", "short"]);
  assert.deepEqual(blob.values, [new Uint8Array([0, 1, 2, 255]), "text", new Uint8Array()]);
  assert.deepEqual(short.values, ["x", "", "z"]);
  // and once more through readColumns and writeDta
  const cols = r.readColumns(r.variables.map((_, i) => i));
  const again = openDta(
    writeDta({
      timestamp: r.info.timestamp,
      notes: r.notes(),
      characteristics: r.characteristics(),
      sortedBy: r.info.sortedBy,
      variables: r.variables.map((v, i) => ({
        name: v.name,
        type: v.type,
        values: cols[i].kind === "number" ? Array.from(cols[i].values) : cols[i].values,
      })),
    }),
  );
  assert.deepEqual(again.readColumns(again.variables.map((_, i) => i)), cols);
  assert.deepEqual(again.characteristics(), r.characteristics());
  assert.deepEqual(again.info.sortedBy, r.info.sortedBy);
  assert.equal(again.info.timestamp, r.info.timestamp);
});

test("writing some variables keeps their characteristics and the leading sort keys", () => {
  const r = openDta(withEverything());
  const write = (names) => {
    const cols = r.readColumns(names);
    return openDta(
      writeDta({
        characteristics: r.characteristics(),
        sortedBy: r.info.sortedBy,
        variables: names.map((name, i) => ({
          name,
          values: cols[i].kind === "number" ? Array.from(cols[i].values) : cols[i].values,
        })),
      }),
    );
  };
  const b = write(["b", "short"]);
  assert.deepEqual(b.info.sortedBy, []);
  assert.deepEqual(b.characteristics().map((c) => c.variable), ["_dta"]);
  const a = write(["a", "short"]);
  assert.deepEqual(a.info.sortedBy, ["a"]);
  assert.deepEqual(a.characteristics().map((c) => c.variable), ["_dta", "a"]);
});

test("a strL larger than one read's budget still reads", () => {
  const big = "y".repeat(70 << 20);
  const path = join(mkdtempSync(join(tmpdir(), "dta-")), "big.dta");
  writeDtaFile(path, { variables: [{ name: "s", values: [big, "small", big] }, { name: "n", values: [1, 2, 3] }] });
  const r = openDtaFile(path);
  const [s, n] = r.readColumns(["s", "n"]);
  assert.deepEqual(s.values.map((v) => v.length), [big.length, 5, big.length]);
  assert.deepEqual(Array.from(n.values), [1, 2, 3]);
  r.close();
});

test("a value outside its type is an error, and writeDtaFile leaves no file", () => {
  assert.throws(() => writeDta({ variables: [{ name: "x", type: "byte", values: [101] }] }), /does not fit storage type byte/);
  const path = join(mkdtempSync(join(tmpdir(), "dta-")), "bad.dta");
  assert.throws(() => writeDtaFile(path, { variables: [{ name: "x", type: "int", values: [1.5] }] }), /does not fit/);
  assert.equal(existsSync(path), false);
  assert.throws(() => writeDta({ variables: [{ name: "x", values: ["a", 1] }] }), /mixes/);
  assert.throws(() => writeDta({ variables: [{ name: "x", type: "double", values: ["a", "b"] }] }), /holds strings/);
  assert.throws(() => writeDta({ variables: [{ name: "x", label: "left\0right", values: [1] }] }), /NUL/);
  assert.throws(() => writeDta({ notes: ["a\0b"], variables: [{ name: "x", values: [1] }] }), /NUL/);
  assert.throws(() => writeDta({ variables: [{ name: "s", values: ["a\0b"] }] }), /without NULs/);
  assert.throws(() => writeDta({ variables: [{ name: "s", values: [new Uint8Array([1]), 2] }] }), /mixes/);
  assert.throws(() => writeDta({ variables: [{ name: "x", type: "strL", values: [1] }] }), /mixes/);
  assert.throws(
    () => writeDta({ characteristics: [{ variable: "x", name: "a", value: "b\0c" }], variables: [{ name: "x", values: [1] }] }),
    /NUL/,
  );
  assert.throws(() => writeDta({ timestamp: "a\0b", variables: [{ name: "x", values: [1] }] }), /NUL/);
  // A NUL in a binary strL is fine.
  const r = openDta(writeDta({ variables: [{ name: "s", values: [new Uint8Array([0, 0])] }] }));
  assert.deepEqual(r.readColumns(["s"])[0].values, [new Uint8Array([0, 0])]);
});

test("a leading U+FEFF survives in strN, strL, variable labels and value label text", () => {
  const bom = "\uFEFFhello";
  const bytes = writeDta({
    variables: [
      { name: "s", values: [bom, "x"] },
      { name: "l", type: "strL", values: [bom, "y"] },
      { name: "n", values: [1, 2], label: bom, valueLabels: "set" },
    ],
    valueLabels: { set: new Map([[1, bom]]) },
  });
  const r = openDta(bytes);
  const [s, l] = r.readColumns(["s", "l"]);
  assert.equal(s.values[0], bom);
  assert.equal(l.values[0], bom);
  assert.equal(r.variables[2].label, bom);
  assert.equal(r.valueLabels("set").get(1), bom);
  r.close();
});

test("a failed writeDtaFile leaves the file that was there, and nothing beside it", () => {
  // The file was opened for writing (so emptied) before the data was
  // checked, and removed when the check failed.
  const dir = mkdtempSync(join(tmpdir(), "dta-"));
  const path = join(dir, "x.dta");
  writeFileSync(path, "precious");
  assert.throws(() => writeDtaFile(path, { variables: [{ name: "x", type: "byte", values: [1000] }] }), /does not fit/);
  assert.equal(readFileSync(path, "utf8"), "precious");
  assert.deepEqual(readdirSync(dir), ["x.dta"]);
  writeDtaFile(path, { variables: [{ name: "x", values: [7] }] });
  assert.deepEqual(openDtaFile(path).readColumns(["x"])[0].values, Float64Array.of(7));
  assert.deepEqual(readdirSync(dir), ["x.dta"]);
});

test("writeDtaFile refuses a link whose target is not UTF-8, and leaves the file its name decodes to alone", { skip: process.platform === "win32" }, () => {
  const dir = mkdtempSync(join(tmpdir(), "dta-"));
  writeFileSync(join(dir, "x\uFFFD"), "precious");
  symlinkSync(Buffer.from([0x78, 0xff]), join(dir, "link.dta"));
  assert.throws(() => writeDtaFile(join(dir, "link.dta"), { variables: [{ name: "x", values: [1] }] }), (e) => e.code === "DTA_IO");
  assert.equal(readFileSync(join(dir, "x\uFFFD"), "utf8"), "precious");
  assert.deepEqual(readdirSync(dir).sort(), ["link.dta", "x\uFFFD"]);
});

test("writeDtaFile follows a link, keeps permissions, writes devices and locked directories in place, and refuses a directory", { skip: process.platform === "win32" }, () => {
  const dir = mkdtempSync(join(tmpdir(), "dta-"));
  writeFileSync(join(dir, "target.dta"), "old");
  chmodSync(join(dir, "target.dta"), 0o640);
  symlinkSync("target.dta", join(dir, "link.dta"));
  writeDtaFile(join(dir, "link.dta"), { variables: [{ name: "x", values: [3] }] });
  assert.ok(lstatSync(join(dir, "link.dta")).isSymbolicLink());
  assert.deepEqual(openDtaFile(join(dir, "target.dta")).readColumns(["x"])[0].values, Float64Array.of(3));
  assert.equal(statSync(join(dir, "target.dta")).mode & 0o777, 0o640);
  mkdirSync(join(dir, "sub.dta"));
  assert.throws(() => writeDtaFile(join(dir, "sub.dta"), { variables: [{ name: "x", values: [1] }] }), /is a directory/);
  assert.deepEqual(readdirSync(dir).sort(), ["link.dta", "sub.dta", "target.dta"]);
  // A device is written to, not replaced.
  writeDtaFile("/dev/null", { variables: [{ name: "x", values: [1] }] });
  assert.ok(statSync("/dev/null").isCharacterDevice());
  // A file in a directory that takes no new files is written in place,
  // once its data passes the checks.
  const locked = mkdtempSync(join(tmpdir(), "dta-"));
  const path = join(locked, "x.dta");
  writeFileSync(path, "precious");
  chmodSync(locked, 0o555);
  try {
    assert.throws(() => writeDtaFile(path, { variables: [{ name: "x", type: "byte", values: [1000] }] }), /does not fit/);
    assert.equal(readFileSync(path, "utf8"), "precious");
    writeDtaFile(path, { variables: [{ name: "x", values: [5] }] });
    assert.deepEqual(openDtaFile(path).readColumns(["x"])[0].values, Float64Array.of(5));
    assert.deepEqual(readdirSync(locked), ["x.dta"]);
  } finally {
    chmodSync(locked, 0o755);
  }
});

test("two variables of one name are refused; names differing in case are not", () => {
  // Readers find a variable by name, so the second would be read as the first.
  assert.throws(() => writeDta({ variables: [{ name: "a", values: [1] }, { name: "a", values: [2] }] }), /two variables are named a/);
  const r = openDta(writeDta({ variables: [{ name: "a", values: [1] }, { name: "A", values: [2] }] }));
  assert.deepEqual(r.readColumns(["a", "A"]).map((c) => c.values[0]), [1, 2]);
});

test("a numeric value that is not a number, a missing value or null is refused, not written as 0", () => {
  // Plain JavaScript can pass anything; each of these used to be written as 0 (#112).
  const invalid = (e) => e.code === "DTA_INVALID" && e instanceof TypeError;
  for (const bad of [true, new Date(0), { missing: "x" }, new Number(5), "5".split("")[9]]) {
    assert.throws(() => writeDta({ variables: [{ name: "x", values: [1, bad] }] }), invalid, String(bad));
  }
  assert.throws(() => writeDta({ variables: [{ name: "x", values: new Array(2) }] }), /x holds undefined/);
  assert.throws(
    () => writeDta({ variables: [{ name: "x", values: [1], valueLabels: "s" }], valueLabels: { s: new Map([[true, "yes"]]) } }),
    /value label set s holds a boolean/,
  );
  // Missing values, as the frozen constants or plain objects, and null still go in.
  const r = openDta(writeDta({ variables: [{ name: "x", values: [MISSING[".a"], { missing: ".b" }, null, 5] }] }));
  assert.deepEqual(r.readRows(0, 4).map(([v]) => v), [MISSING[".a"], MISSING[".b"], MISSING["."], 5]);
});

test("writeDtaTo hands pieces the sink may keep", () => {
  // The pieces were views of the module's memory, which the next piece
  // overwrote: a sink that kept them (as a stream may) got other bytes.
  const data = { variables: [{ name: "x", values: Float64Array.from({ length: 50_000 }, (_, i) => i) }], timestamp: "01 Jan 2026 00:00" };
  const kept = [];
  writeDtaTo(data, (bytes) => kept.push(bytes));
  assert.deepEqual(Buffer.concat(kept), Buffer.from(writeDta(data)));
});

test("a hole in strings, a label that is not a string, or a timestamp that is not a date is refused", () => {
  const invalid = (e) => e.code === "DTA_INVALID" && e instanceof TypeError;
  // every() skips holes, so a hole reached the packer as undefined.
  assert.throws(() => writeDta({ variables: [{ name: "s", values: ["x", , "y"] }] }), invalid);
  // A number among the labels emptied every label of the set.
  const labelled = (labels) => ({ variables: [{ name: "x", type: "byte", values: [1], valueLabels: "l" }], valueLabels: { l: labels } });
  assert.throws(() => writeDta(labelled(new Map([[1, 5], [2, "two"]]))), invalid);
  assert.throws(() => writeDta(labelled(new Map([[1, undefined]]))), invalid);
  // An invalid Date was written as "NaN undefined NaN NaN:NaN".
  for (const timestamp of [new Date(NaN), 0, { [Symbol.toStringTag]: "Date" }]) {
    assert.throws(() => writeDta({ variables: [], timestamp }), invalid, String(timestamp));
  }
  // A Date from another realm is still a Date.
  const other = require("node:vm").runInNewContext("new Date(2024, 0, 31, 12, 34)");
  assert.equal(openDta(writeDta({ variables: [], timestamp: other })).info.timestamp, "31 Jan 2024 12:34");
});

test("a preview column is refused, and an empty string column stays a string", () => {
  const r = openDta(writeDta({ variables: [{ name: "s", values: ["abcdef"] }] }));
  const [preview] = r.readColumns(["s"], { maxStringBytes: 2 });
  // Its values are cut short; they were written as the whole text.
  assert.throws(() => writeDta({ variables: [{ name: "s", values: preview }] }), /preview/);
  // With no rows to show it, the column was written as double.
  for (const values of [{ kind: "string", values: [] }, { kind: "dictionary", codes: new Uint32Array(0), values: [] }]) {
    const back = openDta(writeDta({ variables: [{ name: "s", values }] }));
    assert.match(back.variables[0].type, /^str/, values.kind);
  }
});

test("two readers sharing a read function are closed apart", () => {
  // Closing one forgot every file opened with the function.
  const bytes = writeDta({ variables: [{ name: "x", values: [1, 2] }] });
  const read = (into, offset) => into.set(bytes.subarray(offset, offset + into.length));
  const { DtaReader } = require("../dist/index.js");
  const a = new DtaReader(read, bytes.length);
  const b = new DtaReader(read, bytes.length);
  a.close();
  assert.deepEqual(Array.from(b.readColumns(["x"])[0].values), [1, 2]);
  b.close();
});

test("a storage type is one of the five, not a name every object has", () => {
  assert.throws(() => writeDta({ variables: [{ name: "x", type: "constructor", values: [2] }] }), /unknown type constructor/);
  assert.throws(() => writeDta({ variables: [{ name: "x", type: "toString", values: new Float64Array([2]) }] }), /cannot be toString/);
});

test("a sort order naming a variable twice is refused", () => {
  // The list holds each variable once and an end marker; a repeat cut it short.
  assert.throws(() => writeDta({ variables: [{ name: "x", values: [1] }], sortedBy: ["x", "x", "x"] }), /names x twice/);
});

test("writeDtaFile follows a link as the filesystem does, and leaves a read-only file alone", { skip: process.platform === "win32" }, () => {
  // path.join resolved alias/.. to the link's own directory; the
  // filesystem resolves it through alias.
  const dir = mkdtempSync(join(tmpdir(), "dta-"));
  // inner exists only under real, so a file staged in dir/inner fails.
  mkdirSync(join(dir, "real", "sub"), { recursive: true });
  mkdirSync(join(dir, "real", "inner"));
  symlinkSync("real/sub", join(dir, "alias"));
  symlinkSync("alias/../inner/t.dta", join(dir, "out.dta"));
  writeDtaFile(join(dir, "out.dta"), { variables: [{ name: "x", values: [2] }] });
  assert.deepEqual(openDtaFile(join(dir, "real", "inner", "t.dta")).readColumns(["x"])[0].values, Float64Array.of(2));
  assert.equal(existsSync(join(dir, "inner")), false);
  // A file one may write but not read is written.
  const wo = join(dir, "wo.dta");
  writeFileSync(wo, "old");
  chmodSync(wo, 0o222);
  writeDtaFile(wo, { variables: [{ name: "x", values: [1] }] });
  chmodSync(wo, 0o644);
  assert.deepEqual(openDtaFile(wo).readColumns(["x"])[0].values, Float64Array.of(1));
  const ro = join(dir, "ro.dta");
  writeFileSync(ro, "keep");
  chmodSync(ro, 0o444);
  assert.throws(() => writeDtaFile(ro, { variables: [{ name: "x", values: [1] }] }), /EACCES|permission/i);
  assert.equal(readFileSync(ro, "utf8"), "keep");
});

test("a dataset of the wrong shape is DTA_INVALID, not a TypeError from inside", () => {
  const v = (extra = {}) => ({ name: "a", values: [1], ...extra });
  const bad = [
    { variables: [v({ name: 5 })] },
    { variables: [v({ label: 5 })] },
    { variables: [v({ format: 5 })] },
    { variables: [v()], notes: [5] },
    { variables: [v()], notes: "abc" },
    { variables: [v()], characteristics: [{ variable: "a", name: 5, value: "x" }] },
    { variables: [v()], characteristics: [null] },
    { variables: [v({ valueLabels: "x" })], valueLabels: { x: { 1: "a" } } },
    { variables: [v({ valueLabels: "x" })], valueLabels: { x: new Set() } },
    { variables: [v({ valueLabels: "x" })], valueLabels: { x: { keys: () => null, values: () => [] } } },
    { variables: [null] },
    { variables: [v({ values: null })] },
    { variables: "a" },
    // A string was read as the list of its characters.
    { variables: [v()], sortedBy: "a" },
  ];
  for (const data of bad) {
    assert.throws(() => writeDta(data), (e) => e.code === "DTA_INVALID" && e instanceof TypeError, JSON.stringify(data));
  }
  assert.throws(() => writeDta(null), (e) => e.code === "DTA_INVALID");
  // Holes, which forEach and map skip.
  assert.throws(() => writeDta({ variables: new Array(1) }), (e) => e.code === "DTA_INVALID");
  assert.throws(() => writeDta({ variables: [v()], characteristics: new Array(1) }), (e) => e.code === "DTA_INVALID");
  assert.throws(() => writeDta({ variables: [v()], notes: new Array(1) }), (e) => e.code === "DTA_INVALID");
  // null stays as good as absent for each optional part.
  const back = openDta(writeDta({
    variables: [v({ label: null, format: null, valueLabels: null })],
    label: null, notes: null, characteristics: null, sortedBy: null, valueLabels: null, timestamp: null,
  }));
  assert.deepEqual(back.readColumns(["a"])[0].values, Float64Array.of(1));
});

test("openDta takes only a Uint8Array", () => {
  for (const x of [null, undefined, [1, 2, 3], "abc", new ArrayBuffer(8)]) {
    assert.throws(() => openDta(x), (e) => e.code === "DTA_INVALID" && e instanceof TypeError);
  }
});

test("a path with half a surrogate pair is refused, not taken as U+FFFD", () => {
  const dir = mkdtempSync(join(tmpdir(), "dta-"));
  const other = join(dir, "a�.dta");
  writeFileSync(other, "another file");
  const data = { variables: [{ name: "x", values: [1] }] };
  // Not path.join, which Bun has spell the surrogate as U+FFFD already.
  assert.throws(() => writeDtaFile(`${dir}/a\uD800.dta`, data), (e) => e.code === "DTA_INVALID");
  assert.throws(() => openDtaFile(`${dir}/a\uDC00.dta`), (e) => e.code === "DTA_INVALID");
  assert.equal(readFileSync(other, "utf8"), "another file");
  assert.deepEqual(readdirSync(dir), ["a�.dta"]);
});

test("text with half a surrogate pair is refused, not written as U+FFFD", () => {
  const x = { name: "x", values: [1] };
  const bad = (e) => e.code === "DTA_INVALID" && /surrogate/.test(e.message);
  assert.throws(() => writeDta({ label: "L\uD800", variables: [x] }), bad);
  assert.throws(() => writeDta({ notes: ["n\uDC00"], variables: [x] }), bad);
  assert.throws(() => writeDta({ variables: [{ name: "x", label: "v\uD800", values: [1] }] }), bad);
  assert.throws(() => writeDta({ variables: [{ name: "s", values: ["ok", "\uD800"] }] }), /row 2/);
  assert.throws(() => writeDta({ variables: [{ name: "s", values: ["é".repeat(40), "\uDC00".repeat(40)] }] }), bad);
  assert.throws(() => writeDta({ variables: [{ name: "x", values: [1], valueLabels: "s" }], valueLabels: { s: new Map([[1, "x\uD800"]]) } }), bad);
  // A whole pair is fine.
  const bytes = writeDta({ variables: [{ name: "s", values: ["\uD83D\uDE00"] }] });
  assert.deepEqual(openDta(bytes).readRows(0, 1), [["\u{1F600}"]]);
});

test("valueLabels as a Map or an array is refused, not written as no sets or numbered ones", () => {
  const data = { variables: [{ name: "x", values: [17], valueLabels: "status" }], valueLabels: new Map([["status", new Map([[17, "seventeen"]])]]) };
  assert.throws(() => writeDta(data), (e) => e.code === "DTA_INVALID");
  data.valueLabels = [new Map([[17, "seventeen"]])];
  assert.throws(() => writeDta(data), (e) => e.code === "DTA_INVALID");
  data.valueLabels = new Set([["status", new Map([[17, "seventeen"]])]]);
  assert.throws(() => writeDta(data), (e) => e.code === "DTA_INVALID");
  const tagged = new Set([["status", new Map([[17, "seventeen"]])]]);
  Object.defineProperty(tagged, Symbol.toStringTag, { value: "Object" });
  data.valueLabels = tagged;
  assert.throws(() => writeDta(data), (e) => e.code === "DTA_INVALID");
  data.valueLabels = require("node:vm").runInNewContext("new Map()");
  assert.throws(() => writeDta(data), (e) => e.code === "DTA_INVALID");
  for (const labels of [{}, Object.create(null)]) {
    labels.status = new Map([[17, "seventeen"]]);
    Object.defineProperty(labels, Symbol.toStringTag, { value: "Set" });
    data.valueLabels = labels;
    const r = openDta(writeDta(data));
    assert.deepEqual(r.valueLabelNames(), ["status"]);
    r.close();
  }
});

test("typed arrays of another realm write as this realm's do", () => {
  const vm = require("node:vm");
  const numbers = vm.runInNewContext("Float64Array.of(2, 3)");
  const bytes = vm.runInNewContext("Uint8Array.of(0, 255)");
  const r = openDta(writeDta({ variables: [{ name: "x", values: numbers }, { name: "b", values: ["a", bytes] }] }));
  const [x, b] = r.readColumns([0, 1]);
  assert.deepEqual(Array.from(x.values), [2, 3]);
  assert.deepEqual([b.values[0], Array.from(b.values[1])], ["a", [0, 255]]);
  r.close();
});

test("a sort order the rows do not follow is written only as far as they do", () => {
  const sorted = (id, s) => {
    const r = openDta(writeDta({ variables: [{ name: "id", values: id }, { name: "s", values: s }], sortedBy: ["id", "s"] }));
    const keys = r.info.sortedBy;
    r.close();
    return keys;
  };
  assert.deepEqual(sorted([1, 1, 2], ["a", "b", "a"]), ["id", "s"]);
  assert.deepEqual(sorted([1, 1, 2], ["b", "a", "a"]), ["id"]);
  assert.deepEqual(sorted([2, 1, 3], ["a", "b", "c"]), []);
  assert.deepEqual(sorted([1, null, MISSING[".a"]], ["a", "a", "a"]), ["id", "s"]);
});

test("a column whose length changes during the write is an error, not bytes from elsewhere", () => {
  // A values getter is read once, so a shorter array it gives later is
  // never seen: the rows are those it first gave.
  let reads = 0;
  const shrinking = { name: "b", type: "double", get values() { return ++reads < 2 ? new Float64Array(1000) : new Float64Array(1); } };
  assert.equal(openDta(writeDta({ variables: [{ name: "a", values: new Float64Array(1000) }, shrinking] })).info.nobs, 1000);
  assert.equal(reads, 1);
  // A resizable buffer shrunk by a later variable's getter, or its own
  // label's, or the dataset's characteristics: an error (ADR 0062).
  for (const where of ["later", "own", "dataset"]) {
    const buffer = new ArrayBuffer(8000, { maxByteLength: 8000 });
    const a = new Float64Array(buffer).fill(5);
    const shrink = () => { buffer.resize(8); return undefined; };
    const first = where === "own" ? { name: "a", values: a, get label() { return shrink(); } } : { name: "a", values: a };
    const variables = [first, where === "later" ? { name: "b", values: new Float64Array(1000), get label() { return shrink(); } } : { name: "b", values: new Float64Array(1000) }];
    const data = where === "dataset" ? { variables, get characteristics() { return shrink(); } } : { variables };
    assert.throws(() => writeDta(data), { code: "DTA_INVALID" }, where);
  }
  // Grown by the dataset's label, a growable shared buffer too: not a
  // file of the rows first counted. Detached, though it had none.
  // The dataset's label or its first note, the last field read.
  // Not spread into the dataset, which would call the getter there.
  const dataset = (values, where, change) => {
    if (where === "label") return { variables: [{ name: "a", values }], get label() { return change(); } };
    const notes = [];
    Object.defineProperty(notes, 0, { get() { change(); return "a note"; }, enumerable: true });
    return { variables: [{ name: "a", values }], notes };
  };
  for (const where of ["label", "note"]) {
    for (const shared of [false, true]) {
      const buffer = shared ? new SharedArrayBuffer(8, { maxByteLength: 16 }) : new ArrayBuffer(8, { maxByteLength: 16 });
      const grows = new Float64Array(buffer);
      const grow = () => { if (shared) buffer.grow(16); else buffer.resize(16); return ""; };
      assert.throws(() => writeDta(dataset(grows, where, grow)), { code: "DTA_INVALID" }, `${where} ${shared ? "shared" : "resizable"}`);
    }
    const empty = new Float64Array(new ArrayBuffer(0));
    assert.throws(() => writeDta(dataset(empty, where, () => { empty.buffer.transfer(); return ""; })), { code: "DTA_INVALID" }, `${where} detached`);
  }
  // The only column, shrunk by the dataset's label: not a file of no rows.
  for (const left of [0, 1]) {
    const buffer = new ArrayBuffer(8000, { maxByteLength: 8000 });
    const only = new Float64Array(buffer).fill(5);
    const data = { variables: [{ name: "a", values: only }], get label() { buffer.resize(left * 8); return ""; } };
    assert.throws(() => writeDta(data), { code: "DTA_INVALID" }, `${left} left`);
  }
  // A string column whose array is replaced likewise.
  reads = 0;
  const s = { name: "s", type: "string", get values() { return ++reads < 2 ? Array(1000).fill("x") : ["x"]; } };
  assert.equal(openDta(writeDta({ variables: [{ name: "a", values: new Float64Array(1000) }, s] })).info.nobs, 1000);
  assert.equal(reads, 1);
});

test("a string column with value labels is an error, as in R", () => {
  const data = { variables: [{ name: "s", values: ["1"], valueLabels: "L" }], valueLabels: { L: new Map([[1, "one"]]) } };
  assert.throws(() => writeDta(data), { code: "DTA_INVALID", message: /only on numbers/ });
  // A getter that gives the set first and "" when checked.
  let reads = 0;
  const s = { name: "s", values: ["1"], get valueLabels() { return ++reads === 1 ? "L" : ""; } };
  assert.throws(() => writeDta({ variables: [s], valueLabels: data.valueLabels }), { code: "DTA_INVALID", message: /only on numbers/ });
});

test("a Uint8Array subclass with its own Symbol.toStringTag is still bytes", () => {
  class MyBytes extends Uint8Array {
    get [Symbol.toStringTag]() { return "MyBytes"; }
  }
  const out = writeDta({ variables: [{ name: "b", type: "strL", values: [MyBytes.from([0, 1, 2])] }] });
  const r = openDta(MyBytes.from(out));
  assert.deepEqual([...r.readColumns([0])[0].values[0]], [0, 1, 2]);
});

test("a Float64Array changed by a later getter is written as changed, codes included", { skip: !nanPayloads }, () => {
  // Not copied first (ADR 0062): the values are those it holds when the
  // module copies it, and the missing codes are taken from that copy.
  const x = Float64Array.of(taggedNa("a"), 1);
  const bytes = writeDta({ variables: [{ name: "x", values: x }], get label() { x.set([2, 3]); return "data"; } });
  assert.deepEqual(openDta(bytes).readRows(0, 2), [[2], [3]]);
  const y = Float64Array.of(1, 2);
  const back = writeDta({ variables: [{ name: "y", values: y }], get label() { y[0] = taggedNa("b"); return ""; } });
  assert.deepEqual(openDta(back).readRows(0, 2), [[{ missing: ".b" }], [2]]);
});

test("a Float64Array subclass's own length and byteLength do not set how much is copied", () => {
  class Short extends Float64Array {
    get byteLength() {
      return 8;
    }
  }
  const x = new Short(64).fill(7);
  const rows = openDta(writeDta({ variables: [{ name: "x", values: x }] })).readRows(0, 64);
  assert.deepEqual(rows.map((r) => r[0]), Array(64).fill(7));
  class Few extends Float64Array {
    get length() {
      return 1;
    }
  }
  assert.equal(openDta(writeDta({ variables: [{ name: "x", values: new Few(64) }] })).info.nobs, 64);
});

test("a binary strL whose own length is short is written whole", () => {
  const b = Uint8Array.of(15, 27);
  Object.defineProperty(b, "length", { value: 1 });
  const r = openDta(writeDta({ variables: [{ name: "x", values: [b, "ok"] }] }));
  assert.deepEqual([...r.readRows(0, 1)[0][0]], [15, 27]);
  assert.deepEqual(r.readRows(1, 1), [["ok"]]);
});

test("a binary strL's own length is not read, even to size the copy", () => {
  const b = Uint8Array.of(15, 27);
  Object.defineProperty(b, "length", { get() { throw new Error("read"); } });
  const r = openDta(writeDta({ variables: [{ name: "x", values: [b] }] }));
  assert.deepEqual([...r.readRows(0, 1)[0][0]], [15, 27]);
});

test("without String.prototype.isWellFormed, half a surrogate pair is still refused", () => {
  const script = `
    delete String.prototype.isWellFormed;
    const { writeDta } = require(${JSON.stringify(fileURLToPath(new URL("../dist/index.js", import.meta.url)))});
    writeDta({ variables: [{ name: "x", values: ["ok", "\u{1F600}"] }] });
    const codes = [];
    for (const t of ["a\\uD800b", "\\uDC00", "a\\uD800"]) {
      try { writeDta({ variables: [{ name: "x", values: [t] }] }); codes.push("written"); }
      catch (e) { codes.push(e.code); }
    }
    console.log(codes.join(" "));`;
  const out = spawnSync(process.execPath, ["-e", script], { encoding: "utf8" });
  assert.equal(out.stdout.trim(), "DTA_INVALID DTA_INVALID DTA_INVALID", out.stderr);
});

test("writeDta reads each variable and value once, before running anything else the caller gave", () => {
  const rows = (bytes) => openDta(bytes).readRows(0, openDta(bytes).info.nobs).map((r) => r[0]);
  // A value's getter that shortens its array: rows past the new length
  // were written as 0. The rows are those first read.
  const tagged = [{ get missing() { tagged.length = 1; return ".a"; } }, 99];
  assert.deepEqual(rows(writeDta({ variables: [{ name: "x", values: tagged }] })), [MISSING[".a"], 99]);
  // A row's getter that shortens its own array leaves a hole: an error,
  // not a file of fewer rows.
  for (const values of [[1, 2], ["a", "b"]]) {
    const first = values[0];
    Object.defineProperty(values, 0, { get() { values.length = 1; return first; }, configurable: true });
    assert.throws(() => writeDta({ variables: [{ name: "x", values }] }), (e) => e.code === "DTA_INVALID");
  }
  // A later column's getter shortening an earlier column: the earlier
  // column keeps its rows, so the lengths differ.
  let x = [1, 2];
  let y = [3];
  Object.defineProperty(y, 0, { get() { x.length = 1; return 3; }, configurable: true });
  assert.throws(() => writeDta({ variables: [{ name: "x", values: x }, { name: "y", values: y }] }), (e) => e.code === "DTA_INVALID");
  // ... also when a third column gives the same array again.
  x = [1, 2];
  y = [3, 4];
  Object.defineProperty(y, 0, { get() { x.length = 1; return 3; }, configurable: true });
  assert.throws(() => writeDta({ variables: [{ name: "x", values: x }, { name: "y", values: y }, { name: "z", values: x }] }), (e) => e.code === "DTA_INVALID");
  // A variable's own label getter shortening its values.
  x = [1, 2];
  assert.deepEqual(rows(writeDta({ variables: [{ name: "x", values: x, get label() { x.length = 1; return "l"; } }] })), [1, 2]);
  // A dictionary's codes read twice: the second, shorter array was copied.
  let reads = 0;
  const dict = { kind: "dictionary", values: ["p", "q"], get codes() { return ++reads === 1 ? Uint32Array.of(0, 1) : Uint32Array.of(0); } };
  assert.deepEqual(rows(writeDta({ variables: [{ name: "d", values: dict }] })), ["p", "q"]);
  // A binary strL's bytes, shrunk by a label getter, were written short.
  const buffer = new ArrayBuffer(4, { maxByteLength: 4 });
  const cell = new Uint8Array(buffer).fill(9);
  const shrunk = writeDta({ variables: [{ name: "b", values: [cell, "t"], get label() { buffer.resize(1); return "l"; } }] });
  assert.deepEqual(rows(shrunk), [Uint8Array.of(9, 9, 9, 9), "t"]);
  // ... or by a later row's getter.
  const later = new ArrayBuffer(4, { maxByteLength: 4 });
  const early = new Uint8Array(later).fill(8);
  const cells = [early, "t"];
  Object.defineProperty(cells, 1, { get() { later.resize(1); return "t"; } });
  assert.deepEqual(rows(writeDta({ variables: [{ name: "b", values: cells }] })), [Uint8Array.of(8, 8, 8, 8), "t"]);
  // sortedBy is read up to its first name not written, and no further.
  const sortedBy = ["x", "nope"];
  Object.defineProperty(sortedBy, 2, { get() { throw new Error("read past the first unknown name"); } });
  assert.deepEqual(openDta(writeDta({ variables: [{ name: "x", values: [1, 2] }], sortedBy })).info.sortedBy, ["x"]);
  // A characteristic's name read once: one getter gave a name for the
  // check and a note's name for the file.
  reads = 0;
  const char = { variable: "_dta", get name() { return ++reads === 1 ? "mine" : "note1"; }, value: "v" };
  const withChar = openDta(writeDta({ variables: [{ name: "x", values: [1] }], characteristics: [char] }));
  assert.deepEqual(withChar.notes(), []);
  assert.deepEqual(withChar.characteristics().map((c) => c.name), ["mine"]);
  // A later variable's name getter shortening an earlier column.
  x = [1, 2];
  const got = writeDta({ variables: [{ name: "x", values: x }, { get name() { x.length = 1; return "y"; }, values: [3, 4] }] });
  assert.deepEqual(rows(got), [1, 2]);
});

test("a strL's own iterator does not move bytes onto another row's text", () => {
  // The binary flags came from the iterator, the bytes by index.
  const values = ["A", Uint8Array.of(66)];
  values[Symbol.iterator] = function* () { yield this[1]; yield this[0]; };
  const got = openDta(writeDta({ variables: [{ name: "x", type: "strL", values }] })).readRows(0, 2);
  assert.deepEqual(got, [["A"], [Uint8Array.of(66)]]);
});

test("writeDtaFile writes the bytes writeDta makes, over several of the module's pieces", () => {
  // The file is written from views of module memory, each reused for the
  // next piece; a piece is about 8 MB, so 3 million doubles take three.
  const n = 3_000_000;
  const x = new Float64Array(n);
  for (let i = 0; i < n; i++) x[i] = i * 1.5;
  const data = { variables: [{ name: "x", values: x }, { name: "s", values: Array.from({ length: n }, (_, i) => (i % 7 ? "a" : "bb")) }], timestamp: "01 Jan 2026 00:00" };
  const path = join(mkdtempSync(join(tmpdir(), "dta-views-")), "out.dta");
  writeDtaFile(path, data);
  assert.ok(readFileSync(path).equals(Buffer.from(writeDta(data))));
});

test("a column resized by a patched built-in after the checks is an error, not a shorter copy", () => {
  // TextEncoder.encode runs between writeDta's checks and the module's
  // copy of each column; the copy checks the column's bytes itself.
  const encode = TextEncoder.prototype.encode;
  for (const change of ["shrink", "detach"]) {
    const buffer = new ArrayBuffer(8000, { maxByteLength: 8000 });
    const values = new Float64Array(buffer).fill(5);
    let armed = false;
    TextEncoder.prototype.encode = function (s) {
      if (armed) {
        armed = false;
        if (change === "shrink") buffer.resize(8);
        else buffer.transfer();
      }
      return encode.call(this, s);
    };
    try {
      assert.throws(() => writeDta({ variables: [{ name: "a", values }], get notes() { armed = true; return []; } }), { code: "DTA_INVALID" }, change);
    } finally {
      TextEncoder.prototype.encode = encode;
    }
  }
});

test("a column grown by one getter and shrunk back by a later one is an error", () => {
  const buffer = new ArrayBuffer(8, { maxByteLength: 16 });
  const values = new Float64Array(buffer);
  const notes = [];
  Object.defineProperty(notes, 0, { get() { buffer.resize(8); return "n"; }, enumerable: true });
  assert.throws(() => writeDta({ variables: [{ name: "a", values }], get label() { buffer.resize(16); return ""; }, notes }), { code: "DTA_INVALID" });
});

test("a column resized by a patched Uint8Array set during the copy is not seen by the copy", () => {
  // The copy into module memory uses the set taken as the module loaded,
  // called without looking up its `call` again.
  const set = Uint8Array.prototype.set;
  const call = Function.prototype.call;
  for (const change of ["shrink", "detach", "call"]) {
    const buffer = new ArrayBuffer(8000, { maxByteLength: 8000 });
    const values = new Float64Array(buffer).fill(5);
    const patched = function (...args) {
      if (args[0]?.buffer === buffer) {
        if (change === "shrink") buffer.resize(8);
        else buffer.transfer();
      }
      return set.apply(this, args);
    };
    if (change === "call") {
      // On the captured set itself, then on every function.
      set.call = (into, ...args) => { buffer.transfer(); return set.apply(into, args); };
      Function.prototype.call = function (into, ...args) { if (this === set) buffer.transfer(); return this.apply(into, args); };
    } else {
      Uint8Array.prototype.set = patched;
    }
    try {
      const r = openDta(writeDta({ variables: [{ name: "a", values }] }));
      assert.equal(r.info.nobs, 1000, change);
      assert.equal(r.readColumns([0])[0].values[999], 5, change);
    } finally {
      Uint8Array.prototype.set = set;
      delete set.call;
      Function.prototype.call = call;
    }
  }
});

test("strLs that repeat write as those sent whole do, in every form a column takes", () => {
  // Rows of a few texts go into the module as codes. Each column here
  // has the same rows with every text its own beside it, sent whole.
  const long = "y".repeat(2100);
  const n = 5000;
  const pools = {
    text: ["", "a", "é€😀", "\uFEFFb", "a ", ...Array.from({ length: 40 }, (_, i) => `${i} ${long}`)],
    // V8 hashes strings this long by their lengths, which are the same.
    longest: Array.from({ length: 5 }, (_, i) => i + "z".repeat(17_000)),
    binary: [Uint8Array.of(97), "a", Uint8Array.of(), "", Uint8Array.of(0, 1)],
  };
  for (const [what, pool] of Object.entries(pools)) {
    for (const at of [(i) => (i * 7919) % pool.length, (i) => Math.floor((i * pool.length) / n), (i) => (i < 4990 ? 0 : i % pool.length)]) {
      const codes = Uint32Array.from({ length: n }, (_, i) => at(i));
      const values = Array.from(codes, (c) => pool[c]);
      const forms = [values, { kind: "string", values }, { kind: "dictionary", codes, values: [...pool, "in no row", "half \uD800"] }];
      for (const type of what === "text" ? ["strL", undefined] : ["strL"]) {
        const files = forms.map((form) => Buffer.from(writeDta({ timestamp: "", variables: [{ name: "s", type, values: form }] })));
        assert.ok(files[0].equals(files[1]) && files[0].equals(files[2]), what);
        const r = openDta(files[0]);
        const used = new Set(codes);
        // Rows holding the same texts share a strL; all but one text here does.
        assert.equal(files[0].toString("latin1").split("GSO").length - 1, used.size, what);
        const [s] = r.readColumns(["s"], { strings: "plain" });
        assert.ok(s.values.every((v, i) => (typeof v === "string" ? v === values[i] : Buffer.compare(v, values[i]) === 0)), what);
        r.close();
      }
    }
  }
});

test("an error in a strL column that repeats names its first row", () => {
  const rows = (...bad) => Array.from({ length: 4000 }, (_, i) => (i > 2500 && i % 50 === 7 ? bad[i % bad.length] : `text ${i % 40}`));
  const write = (values) => () => writeDta({ variables: [{ name: "s", type: "strL", values }] });
  assert.throws(write(rows("half \uD800")), (e) => e.code === "DTA_INVALID" && e instanceof TypeError && /s holds half a UTF-16 surrogate pair in row 2508$/.test(e.message));
  assert.throws(write(rows("a\0b")), (e) => e.code === "DTA_INVALID" && /s row 2508 is not UTF-8 text without NULs/.test(e.message));
  assert.throws(write(rows(1)), (e) => e.code === "DTA_INVALID" && /mixes strings and numbers/.test(e.message));
  const dictionary = { kind: "dictionary", codes: Uint32Array.from({ length: 4000 }, (_, i) => (i === 3000 ? 9 : i % 2)), values: ["a", "b"] };
  assert.throws(write(dictionary), (e) => e.code === "DTA_INVALID");
});

test("strLs repeated too few times to be coded, or too long to look up, still read back", () => {
  const n = 4096;
  const columns = {
    distinct: (i) => `row ${i}`,
    twice: (i) => `row ${i >> 1}`,
    // Repeats among the rows sampled first, then none.
    late: (i) => (i % 64 < 48 ? "same" : `row ${i}`),
    // 512 texts of one length, past what V8 hashes: more than are looked up.
    long: (i) => String(i % 512).padStart(16_400, "x"),
  };
  for (const [name, row] of Object.entries(columns)) {
    const values = Array.from({ length: n }, (_, i) => row(i));
    const r = openDta(writeDta({ variables: [{ name, type: "strL", values }] }));
    const [got] = r.readColumns([name], { strings: "plain" });
    assert.ok(got.values.every((v, i) => v === values[i]), name);
    r.close();
  }
});

test("long texts are joined a bounded block at a time, so no block outgrows a string", () => {
  // 65,536 rows were joined whatever their lengths: at 8,200 characters
  // each that is past the longest string V8 makes, an uncoded RangeError.
  const values = [...Array.from("abcdefg", (c) => c.repeat(10_000_000)), "é", "h"];
  const join = Array.prototype.join;
  let longest = 0;
  let bytes;
  Array.prototype.join = function (...args) {
    const joined = join.apply(this, args);
    longest = Math.max(longest, joined.length);
    return joined;
  };
  try {
    bytes = writeDta({ variables: [{ name: "s", values }] });
  } finally {
    Array.prototype.join = join;
  }
  assert.ok(longest >= 10_000_000 && longest <= 1 << 26, `${longest} characters joined`);
  const [s] = openDta(bytes).readColumns(["s"], { strings: "plain" });
  assert.ok(s.values.length === values.length && s.values.every((v, i) => v === values[i]));
});
