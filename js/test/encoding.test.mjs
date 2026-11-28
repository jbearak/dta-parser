// Labels are read with "auto" by default; string values only when asked
// (ADR 0048). haven_114.dta holds UTF-8 in a release that predates it.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const { openDta } = require("../dist/index.js");
const fixture = readFileSync(new URL("../../compat/fixtures/haven_114.dta", import.meta.url));

// The label of `count`, overwritten with DOS code page 850 bytes for "niñez años".
const patched = Uint8Array.from(fixture);
const at = Buffer.from(patched).indexOf("An integer\0");
patched.set([0x6e, 0x69, 0xa4, 0x65, 0x7a, 0x20, 0x61, 0xa4, 0x6f, 0x73], at);

const countLabel = (options) => {
  const r = openDta(patched, options);
  try {
    return [r.variables.find((v) => v.name === "count").label, r.info.encoding, r.info.labelEncoding];
  } finally {
    r.close();
  }
};

test("labels are auto and values windows-1252 by default", () => {
  assert.deepEqual(countLabel(), ["niñez años", "windows-1252", "auto"]);
  const r = openDta(fixture);
  assert.equal(r.readColumns([r.variables.findIndex((v) => v.name === "text")])[0].values[1], "cafÃ©");
  r.close();
});

test("an encoding given applies to labels and values", () => {
  assert.deepEqual(countLabel({ encoding: "windows-1252" }), ["ni¤ez a¤os", "windows-1252", "windows-1252"]);
  assert.deepEqual(countLabel({ encoding: "auto" }), ["niñez años", "auto", "auto"]);
  const r = openDta(fixture, { encoding: "auto" });
  assert.deepEqual(r.readColumns([r.variables.findIndex((v) => v.name === "text")])[0].values.slice(1, 3), ["café", "中文"]);
  r.close();
});
