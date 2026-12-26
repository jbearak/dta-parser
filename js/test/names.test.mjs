// Variables asked for by name: which one a name finds, what a name (or
// anything else) that finds none gives, and that names are not searched
// for one at a time.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";

const { openDta, writeDta } = createRequire(import.meta.url)("../dist/index.js");

/** One row: variable `i` holds `i`. */
const file = (names) => writeDta({ variables: names.map((name, i) => ({ name, values: [i] })), timestamp: "x" });
const values = (r, columns) => r.readColumns(columns).map((c) => c.values[0]);

test("names give what their indices give, in the order asked, in every read", () => {
  const names = ["a", "B", "b", "é", "_x"];
  const r = openDta(file(names));
  assert.deepEqual(values(r, ["_x", 0, "b", "b", "B", "é"]), [4, 0, 2, 2, 1, 3]);
  assert.deepEqual(r.readRows(0, 1, ["é", "a"]), [[3, 0]]);
  assert.deepEqual(r.readRowsAt([0, 0], ["b", 4]), [[2, 4], [2, 4]]);
  assert.deepEqual(values(r, []), []);
  r.close();
  // Readers open at once each have their own names.
  const [p, q] = [openDta(file(["x", "y"])), openDta(file(["y", "x"]))];
  assert.deepEqual([values(p, ["x"]), values(q, ["x"]), values(p, ["y"])], [[0], [1], [1]]);
  p.close();
  q.close();
});

test("of two variables of one name, the name finds the first", () => {
  // The writer refuses two of one name, so the file is edited.
  const bytes = Buffer.from(file(["first", "same1", "mid", "same2", "last"]));
  for (const name of ["same1", "same2"]) bytes.write("same0", bytes.indexOf(name), "latin1");
  const r = openDta(bytes);
  assert.deepEqual(r.variables.map((v) => v.name), ["first", "same0", "mid", "same0", "last"]);
  assert.deepEqual(values(r, ["same0", 3, "last", "same0"]), [1, 3, 4, 1]);
  r.close();
});

test("names that objects have are found only when the file has them", () => {
  const own = ["__proto__", "constructor", "toString", "hasOwnProperty", "size"];
  const has = openDta(file(["a", ...own]));
  assert.deepEqual(values(has, own), [1, 2, 3, 4, 5]);
  has.close();
  const lacks = openDta(file(["a"]));
  for (const name of own) assert.throws(() => lacks.readColumns([name]), { code: "DTA_OUT_OF_RANGE", message: `no variable "${name}"` });
  lacks.close();
});

test("anything that is neither a name nor an index of the file is DTA_OUT_OF_RANGE, and the next read works", () => {
  const r = openDta(file(["x", "y"]));
  const bad = [
    ["nope", '"nope"'], ["X", '"X"'], ["x ", '"x "'], ["", '""'], ["0", '"0"'], ["NaN", '"NaN"'],
    [-1, "-1"], [2, "2"], [0.5, "0.5"], [NaN, "null"], [Infinity, "null"],
    [undefined, "undefined"], [null, "null"], [true, "true"], [["x"], '["x"]'], [{ name: "x" }, '{"name":"x"}'],
    [new String("x"), '"x"'], [new Number(0), "0"], [Symbol("x"), "undefined"],
  ];
  // Twice: before a name has been found, and after.
  for (let round = 0; round < 2; round++) {
    for (const [column, shown] of bad) {
      const refused = (e) => {
        assert.ok(e instanceof RangeError);
        assert.equal(e.code, "DTA_OUT_OF_RANGE");
        assert.equal(e.message, `no variable ${shown}`);
        return true;
      };
      assert.throws(() => r.readColumns(["x", column]), refused);
      assert.throws(() => r.readRows(0, 1, [column]), refused);
      assert.throws(() => r.readRowsAt([0], [column, "y"]), refused);
    }
    // A hole is undefined.
    assert.throws(() => r.readColumns([, "x"]), { code: "DTA_OUT_OF_RANGE", message: "no variable undefined" });
    assert.deepEqual(values(r, ["y", "x"]), [1, 0]);
  }
  r.close();
  assert.throws(() => r.readColumns(["x"]), { code: "DTA_CLOSED" });
  assert.throws(() => r.readColumns(["nope"]), { code: "DTA_OUT_OF_RANGE" });
});

test("a frozen reader reads by name", () => {
  const r = Object.freeze(openDta(file(["x", "y"])));
  assert.deepEqual(values(r, ["y", "x"]), [1, 0]);
});

test("reading by name looks at each variable's name once, however many names and reads", () => {
  const n = 300;
  const names = Array.from({ length: n }, (_, i) => `v${i}`);
  const r = openDta(file(names));
  let looks = 0;
  // `variables` is read-only in TypeScript only: this one counts.
  r.variables = r.variables.map((v) => ({ ...v, get name() { looks++; return v.name; } }));
  const all = Array.from({ length: n }, (_, i) => i);
  assert.deepEqual(values(r, names), all);
  assert.deepEqual(r.readRows(0, 1, names), [all]);
  assert.deepEqual(r.readRowsAt([0], names), [all]);
  for (const name of names) r.readColumns([name]);
  assert.equal(looks, n);
  r.close();
});
