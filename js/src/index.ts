// @jbearak/dta-parser: read Stata .dta files, synchronously.

import * as wasm from "./wasm";
import { dtaError, isAllocationFailure, type DtaError, type ErrorCode } from "./errors";
import type { EncodingName, ReadAt } from "./wasm";

export type { DtaError, EncodingName, ErrorCode, ReadAt };

import { MISSING, MISSING_NAMES, isMissing, missingValue, typedArrayKind, typedBytes, typedLength, type Cell, type Missing, type MissingName, type ValueLabels } from "./values";
import { codeTexts, packNumbers, packTexts, wellFormed } from "./shared";
import { NAN_PAYLOADS, applyCodes, codesOf, missingCode } from "./tagged";

export type { Cell, Missing, MissingName, ValueLabels };

// The same objects and functions as /format exports: build.mjs makes
// this import the /format bundle, so there is one copy at run time.
export { MISSING, NA, dtaKey, dtaKeys, isMissing, isTaggedNa, missingCode, missingCodes, missingValue, naTag, stataKey, stataKeys, taggedNa } from "./format-entry";

/** One variable's descriptor, as the file stores it. */
export interface Variable {
  name: string;
  /** Storage type: byte, int, long, float, double, str1 to str2045, or strL. */
  type: string;
  /** Display format, such as `%9.0g`. */
  format: string;
  /** Variable label; empty when there is none. */
  label: string;
  /** Name of the value label set attached; empty when there is none. */
  valueLabels: string;
  /**
   * Set by readers of formats that have it, such as Parquet; a .dta
   * reader never sets it. A date's, time's or
   * timestamp's unit: values count days, seconds, ms, µs or ns since
   * 1970-01-01 (since midnight for a time).
   */
  unit?: "day" | "s" | "ms" | "us" | "ns";
  /** As `unit`: a timestamp that is an instant, the zone it is shown in. */
  timeZone?: string;
  /**
   * As `unit`: a categorical's levels, in order (null when the file does
   * not list them), and whether they are ordered.
   */
  categorical?: { levels: string[] | null; ordered: boolean };
}

/**
 * What every reader's `info` says: the file's format, its number of rows,
 * its data label and the variables it is sorted by. `DtaReader.info`
 * (`Info`) says more.
 */
export interface TableInfo {
  /** `"dta"` or `"parquet"`. */
  format: "dta" | "parquet";
  /** Rows (observations). */
  nobs: number;
  /** Data label; empty when there is none. */
  label: string;
  /** Names of the variables the data is sorted by. */
  sortedBy: string[];
  /** A .dta file's timestamp, as the file holds it (see `Info`); a Parquet file has none. */
  timestamp?: string;
}

/** What the file's header says about it. */
export interface Info extends TableInfo {
  format: "dta";
  /** The .dta release, such as 114 or 118. */
  release: number;
  byteOrder: "little" | "big";
  nobs: number;
  /** Data label; empty when there is none. */
  label: string;
  timestamp: string;
  /** How names and string values were decoded: utf-8 from release 118 unless auto was asked for. */
  encoding: EncodingName;
  /** How the data label, variable labels and value labels were decoded: auto unless an encoding was asked for. */
  labelEncoding: EncodingName;
  /** Names of the variables the data is sorted by. */
  sortedBy: string[];
}

/**
 * A numeric variable's values, missing values among them (ADR 0037):
 * `.` is `NA` (R's `NA_real_`) and `.a` to `.z` are NaNs tagged with
 * their letter (`taggedNa`), as R holds them, so a
 * value and its missing code are one number in the array's bytes.
 * `missingCodes(column)` reads them from the bytes on every engine: 0
 * for a number, 1 for `.` and 2 to 27 for `.a` to `.z`.
 * `missingCode(values[i])` and `naTag(values[i])` read one value, but
 * only where NaNs keep their payload as numbers (V8: Node, Deno,
 * Chrome; not JavaScriptCore: Bun, Safari) (ADR 0047). Any other NaN is
 * a number.
 */
export interface NumberColumn {
  kind: "number";
  values: Float64Array;
}

/**
 * A string variable's values; binary strLs (and Parquet's binary
 * columns) are Uint8Arrays.
 */
export interface StringColumn {
  kind: "string";
  values: (string | Uint8Array)[];
  /**
   * Parquet files only (a .dta string is never missing): 1 where the
   * value is null, when `values[i]` is an empty string (or an empty
   * Uint8Array in a binary column), else 0.
   */
  missing?: Uint8Array;
}

/**
 * A string variable read with `maxStringBytes`: values hold at most that
 * many of the bytes stored in the file, and `storedBytes[i]` is the full
 * stored length of value `i`, so value `i` was cut exactly when
 * `storedBytes[i] > maxStringBytes`.
 */
export interface PreviewColumn extends StringColumn {
  storedBytes: Uint32Array;
}

/** One variable's values, as `readColumns` returns them. */
export type Column = NumberColumn | StringColumn;

/**
 * A Parquet INT64 column (or a timestamp, or unsigned 64-bit integers)
 * whose values do not all fit a JavaScript number exactly, as a Parquet
 * reader may return it: `values[i]` is a bigint (a BigUint64Array for
 * unsigned 64-bit integers), and where `missing[i]` is 1 the value is
 * null and `values[i]` is 0. A .dta reader never returns one.
 */
export interface BigIntColumn {
  kind: "bigint";
  values: BigInt64Array | BigUint64Array;
  missing: Uint8Array;
}

/** Any column a reader returns. */
export type TableColumn = Column | DictionaryColumn | BigIntColumn;

/** One cell of `readRows` from any reader: a `Cell`, or a bigint from a `BigIntColumn`. */
export type TableCell = Cell | bigint;

/**
 * A string variable's values as a dictionary, which `readColumns` gives
 * with `strings: "dictionary"`: row `i` is `values[codes[i]]`. Codes
 * hold for one `readColumns` call only. Distinct values appear in
 * `values` in the order they first appear.
 */
export interface DictionaryColumn {
  kind: "dictionary";
  codes: Uint32Array;
  values: string[];
  /**
   * Parquet files only: 1 where the value is null (and `codes[i]` means
   * nothing), else 0. A categorical holding `.a` to `.z` in the rows read
   * comes back as a `NumberColumn` of its level numbers instead.
   */
  missing?: Uint8Array;
}

/** Which rows `readColumns` reads, and how it returns strings. */
export interface ReadRange {
  /** First row; default 0. */
  start?: number;
  /** How many rows; default all from `start`. */
  count?: number;
  /**
   * `"dictionary"`: return string variables whose values repeat as a
   * `DictionaryColumn`. A variable with too many distinct values, or
   * with a binary strL, comes back as a `StringColumn`.
   */
  strings?: "plain" | "dictionary";
  /**
   * Keep at most this many of each string's stored bytes (cut back to a
   * whole character), and give each string column `storedBytes` (see
   * `PreviewColumn`). A strL cut by more than 16 KB is read no further
   * than this, but for its last byte. 0 gives lengths alone. Not with
   * `strings: "dictionary"`.
   */
  maxStringBytes?: number;
}

/** A characteristic: named text attached to the dataset or to a variable. Notes are characteristics named `note1`, `note2`, .... */
export interface Characteristic {
  /** `_dta` for the dataset, or a variable's name. */
  variable: string;
  name: string;
  value: string;
}

/** Options for opening a file. */
export interface Options {
  /**
   * How to decode text. By default labels are read with `"auto"`, which
   * works out each word's encoding from its bytes, and string values in
   * files before release 118 as windows-1252. An encoding given is used
   * for both; `"auto"` also applies to string values in any release.
   */
  encoding?: EncodingName;
  /**
   * A strL index another reader of this same file made with
   * `strlIndex()`, so this reader need not scan the file's strLs itself
   * (it may be backed by a SharedArrayBuffer; it is copied). It must come
   * from this file, unchanged since: an index from another file is
   * caught (`DTA_CORRUPT`) when it is adopted or when a strL it lists is
   * read, but not a file rewritten with the same layout.
   */
  strlIndex?: Uint8Array;
}

/**
 * Most rows asked of the wasm module per call; it also stops at 64 MiB.
 * Tests set DTA_TEST_BLOCK_ROWS to split small reads across many calls.
 */
const BLOCK = Number((globalThis as { process?: { env?: Record<string, string | undefined> } }).process?.env?.DTA_TEST_BLOCK_ROWS) || 1 << 20;

// ignoreBOM: a value that starts with U+FEFF keeps it.
const utf8 = new TextDecoder("utf-8", { ignoreBOM: true });

/**
 * `read` as a new function. Made out here, not in the constructor: a
 * closure there would hold the reader, and the registry below would
 * then never see it dropped.
 */
const ownRead = (read: ReadAt): ReadAt => (into, offset) => read(into, offset);

/**
 * Closes the module handles of readers dropped without `close()`, so the
 * module can give its memory back; a file opened by path is closed too,
 * and a file descriptor the caller passed in never is (as `close()`).
 */
const unclosed = new FinalizationRegistry((held: { handle: number; generation: number; read: ReadAt; onClose?: () => void }) => {
  try {
    if (held.generation === wasm.currentGeneration()) wasm.close(held.handle);
  } catch {
    // Nothing to report to: the reader is gone.
  }
  wasm.forget(held.read);
  held.onClose?.();
});

/**
 * Each reader's variables by name, made by its first read that names
 * one: a search per name grew with names times variables. By the
 * `variables` array, not in a field, so a frozen reader still reads.
 */
const places = new WeakMap<readonly Variable[], Map<string, number>>();

/** Where the first variable called `name` is, or -1. */
function placeOf(variables: readonly Variable[], name: string): number {
  let byName = places.get(variables);
  if (!byName) {
    byName = new Map();
    // Last to first, so the first variable of a name is the one kept.
    for (let i = variables.length - 1; i >= 0; i--) byName.set(variables[i].name, i);
    places.set(variables, byName);
  }
  return byName.get(name) ?? -1;
}

/**
 * What `DtaReader` does, and a reader of another format may do too, so
 * one viewer can read either: `info`, `variables`, `readColumns`, `readRows`, `readRowsAt`,
 * `valueLabels` and `close`, and `using`. Every call is synchronous.
 */
export interface TableReader {
  readonly info: TableInfo;
  readonly variables: readonly Variable[];
  /** Read `count` rows from `start` (default all) of the variables given by index or name. */
  readColumns(columns: readonly (number | string)[], range?: ReadRange): TableColumn[];
  /** Rows as arrays of cells, one per variable asked for (default all). */
  readRows(start: number, count: number, columns?: readonly (number | string)[]): TableCell[][];
  /** The rows listed, in their order (repeats allowed), as `readRows` gives them. */
  readRowsAt(rows: readonly number[], columns?: readonly (number | string)[]): TableCell[][];
  /** The value label set `name`, or undefined. */
  valueLabels(name: string): ValueLabels | undefined;
  /** The names of every value label set in the file, used or not, in file order. */
  valueLabelNames(): string[];
  /** Every characteristic, including the notes, in file order. */
  characteristics(): Characteristic[];
  /** The dataset's notes, in order. */
  notes(): string[];
  /** Release the file; further reads throw `DTA_CLOSED`. */
  close(): void;
  [Symbol.dispose](): void;
}

/**
 * `TableReader` with promises, for files read through an async function
 * (such as a remote file): the same members, and the same results.
 */
export interface AsyncTableReader {
  readonly info: TableInfo;
  readonly variables: readonly Variable[];
  /** As `TableReader.readColumns`. */
  readColumns(columns: readonly (number | string)[], range?: ReadRange): Promise<TableColumn[]>;
  /** As `TableReader.readRows`. */
  readRows(start: number, count: number, columns?: readonly (number | string)[]): Promise<TableCell[][]>;
  /** As `TableReader.readRowsAt`. */
  readRowsAt(rows: readonly number[], columns?: readonly (number | string)[]): Promise<TableCell[][]>;
  /** As `TableReader.valueLabels`. */
  valueLabels(name: string): ValueLabels | undefined;
  /** As `TableReader.valueLabelNames`. */
  valueLabelNames(): string[];
  /** As `TableReader.characteristics`. */
  characteristics(): Characteristic[];
  /** As `TableReader.notes`. */
  notes(): string[];
  /** As `TableReader.close`. */
  close(): void;
  [Symbol.dispose](): void;
}

/** An open .dta file. Reads happen only when asked for. */
export class DtaReader implements TableReader {
  readonly info: Info;
  readonly variables: readonly Variable[];
  private handle: number;
  private readonly generation: number;
  private readonly read: ReadAt;
  private labels?: Map<string, ValueLabels>;
  private readonly onClose?: () => void;
  private readonly length: number;

  /** Open a file given a function that reads its bytes. */
  constructor(given: ReadAt, length: number, options: Options = {}, onClose?: () => void) {
    // A function of this reader's own: closing forgets every file opened
    // with the function it is given, which two readers may share.
    const read = ownRead(given);
    this.read = read;
    this.onClose = onClose;
    this.length = length;
    this.handle = wasm.open(read, length, options.encoding);
    this.generation = wasm.currentGeneration();
    let meta;
    try {
      meta = JSON.parse(wasm.metadataJson(this.handle));
      if (options.strlIndex) wasm.adoptStrlIndex(this.handle, options.strlIndex);
    } catch (e) {
      wasm.close(this.handle);
      wasm.forget(read);
      throw e;
    }
    unclosed.register(this, { handle: this.handle, generation: this.generation, read, onClose }, this);
    this.variables = Object.freeze(meta.variables.map((v: Variable) => Object.freeze(v)));
    this.info = Object.freeze({
      format: "dta" as const,
      release: meta.release,
      byteOrder: meta.byteOrder,
      nobs: meta.nobs,
      label: meta.label,
      timestamp: meta.timestamp,
      encoding: meta.encoding,
      labelEncoding: meta.labelEncoding,
      sortedBy: meta.sortedBy.map((i: number) => this.variables[i].name),
    });
  }

  private get open(): number {
    if (this.handle === 0 || this.generation !== wasm.currentGeneration()) throw dtaError("DTA_CLOSED", "the file is closed");
    return this.handle;
  }

  /** The value label set `name`, or undefined if the file has none by that name. */
  valueLabels(name: string): ValueLabels | undefined {
    // Closed is closed, whether or not the labels were read before.
    const handle = this.open;
    if (!this.labels) {
      // Kept only once read whole: a failed read fails again next time.
      const labels = new Map<string, ValueLabels>();
      for (const set of JSON.parse(wasm.valueLabelsJson(handle))) {
        const map: ValueLabels = new Map();
        for (const [code, text] of set.labels) {
          // The first label of a code, as dtaparser's val_label() takes it.
          const key = typeof code === "string" ? MISSING[code] : code;
          if (!map.has(key)) map.set(key, text);
        }
        // The first set of a name, as dtaparser takes it: a file with two
        // would otherwise label values differently in R and here.
        if (!labels.has(set.name)) labels.set(set.name, map);
      }
      this.labels = labels;
    }
    return this.labels.get(name);
  }

  /** The names of every value label set in the file, used or not, in file order. */
  valueLabelNames(): string[] {
    this.valueLabels("");
    return [...this.labels!.keys()];
  }

  /**
   * The file's strL index, as bytes another reader of the same file can
   * take as `strlIndex` (in `Options`) instead of scanning the strLs
   * itself: for readers in several threads. Always the whole index: it
   * scans whatever reads have not needed yet.
   * The layout is versioned; see docs/typescript.md.
   */
  strlIndex(): Uint8Array {
    return wasm.strlIndex(this.open);
  }

  /** Every characteristic in the file, including the notes, in file order. */
  characteristics(): Characteristic[] {
    return JSON.parse(wasm.characteristicsJson(this.open));
  }

  /** The dataset's notes, in order. */
  notes(): string[] {
    return this.characteristics()
      .filter((c) => c.variable === "_dta" && /^note[1-9][0-9]*$/.test(c.name))
      // Numbers without leading zeros, of any length: by length, then text.
      .sort((a, b) => a.name.length - b.name.length || (a.name < b.name ? -1 : a.name > b.name ? 1 : 0))
      .map((c) => c.value);
  }

  private index(column: number | string): number {
    const i = typeof column === "number" ? column : placeOf(this.variables, column);
    if (!Number.isInteger(i) || i < 0 || i >= this.variables.length) {
      throw dtaError("DTA_OUT_OF_RANGE", `no variable ${JSON.stringify(column)}`, undefined, RangeError);
    }
    return i;
  }

  /**
   * Read `count` rows from row `start` (default: all rows) of the given
   * variables, by index or name, in one pass over the file.
   */
  readColumns(columns: readonly (number | string)[], range?: ReadRange & { strings?: "plain"; maxStringBytes?: undefined }): Column[];
  /**
   * Read as above, keeping at most `maxStringBytes` of each string; string
   * variables come back as `PreviewColumn`s.
   */
  readColumns(columns: readonly (number | string)[], range: ReadRange & { strings?: "plain"; maxStringBytes: number }): (NumberColumn | PreviewColumn)[];
  /**
   * Read as above, giving string variables whose values repeat as
   * `DictionaryColumn`s.
   */
  readColumns(columns: readonly (number | string)[], range: ReadRange & { strings: "dictionary" }): (Column | DictionaryColumn)[];
  /** Read as above, with `strings` decided at run time. */
  readColumns(columns: readonly (number | string)[], range?: ReadRange): (Column | DictionaryColumn)[];
  /** The one implementation of the three forms above. */
  readColumns(columns: readonly (number | string)[], range: ReadRange = {}): (Column | DictionaryColumn)[] {
    // Array.from, not map, which skips holes and leaves them in the result.
    const indices = columnIndices(columns, (c) => this.index(c));
    // A number or an array here has no start or count, and read every row.
    if (typeof range !== "object" || range === null || Array.isArray(range)) {
      throw dtaError("DTA_INVALID", `the range must be an object such as { start, count }, not ${describeArg(range)}`, undefined, TypeError);
    }
    const start = range.start ?? 0;
    const count = range.count ?? this.info.nobs - start;
    if (!Number.isInteger(start) || !Number.isInteger(count) || start < 0 || count < 0 || start > this.info.nobs || count > this.info.nobs - start) {
      throw dtaError("DTA_OUT_OF_RANGE", `rows ${start} to ${start + count} are outside 0 to ${this.info.nobs}`, undefined, RangeError);
    }
    return this.gather(indices, count, range, (handle, done, n, flags, cap) => wasm.read(handle, indices, start + done, n, flags, cap));
  }

  /**
   * Read `count` rows of the variables at `indices` into columns, a
   * module call at a time: `fetch` reads up to `n` rows from the `done`th
   * into the handle and says how many it read.
   */
  private gather(
    indices: number[],
    count: number,
    range: ReadRange,
    fetch: (handle: number, done: number, n: number, flags: number, cap: number) => number,
  ): (Column | DictionaryColumn)[] {
    if (range.strings != null && range.strings !== "plain" && range.strings !== "dictionary") {
      throw dtaError("DTA_INVALID", `strings must be "plain" or "dictionary", not ${describeArg(range.strings)}`, undefined, TypeError);
    }
    const asDictionary = range.strings === "dictionary";
    const cap = range.maxStringBytes;
    if (cap !== undefined) {
      if (!Number.isInteger(cap) || cap < 0 || cap > 2 ** 32 - 1) {
        throw dtaError("DTA_INVALID", `maxStringBytes must be a whole number from 0 to 2^32 - 1, not ${cap}`, undefined, RangeError);
      }
      // Cut values would merge in a dictionary.
      if (asDictionary) throw dtaError("DTA_INVALID", 'maxStringBytes cannot be used with strings: "dictionary"', undefined, TypeError);
    }
    // Nothing to read: and rows of no variables take no bytes, so a
    // small file can claim more of them than a block at a time could get
    // through.
    if (indices.length === 0) {
      void this.open;
      return [];
    }
    let out: (Column | DictionaryColumn)[];
    try {
      out = indices.map((i) =>
        !/^str/.test(this.variables[i].type)
          ? { kind: "number", values: new Float64Array(count) }
          : asDictionary
            ? { kind: "dictionary", codes: new Uint32Array(count), values: [] }
            : cap !== undefined
              ? { kind: "string", values: new Array<string | Uint8Array>(count), storedBytes: new Uint32Array(count) }
              : { kind: "string", values: new Array<string | Uint8Array>(count) },
      );
    } catch (e) {
      if (isAllocationFailure(e)) throw dtaError("DTA_TOO_LARGE", `${count} rows of ${indices.length} variables do not fit in memory`, e);
      throw e;
    }
    // Each string column's distinct values so far, while the module
    // codes it.
    const seen: (string | Uint8Array)[][] = indices.map(() => []);
    // Text a read makes into new strings, a call at a time. Rows that
    // repeat a strL share its record in the file, but plain columns get
    // a copy per row: a few MB can claim more than any heap holds. A
    // file's own text decodes to under 4 times its bytes.
    let held = 0;
    const allowed = 4 * this.length + 2 ** 28;
    const handle = this.open;
    try {
      for (let done = 0; done < count; ) {
        const flags = (done === 0 ? wasm.NEW_READ : 0) | (cap === undefined ? wasm.DICTIONARY : 0);
        const n = fetch(handle, done, Math.min(BLOCK, count - done), flags, cap ?? -1);
        for (let k = 0; k < out.length; k++) {
          const column = out[k];
          if (column.kind === "number") {
            column.values.set(wasm.part(handle, k, 0, "f64"), done);
            applyCodes(column.values, wasm.part(handle, k, 1, "u8"), done);
            continue;
          }
          const mode = wasm.mode(handle, k);
          if (mode === 2 || mode === 3) {
            const values = seen[k];
            const fresh = wasm.part(handle, k, 1, "u32");
            if (fresh.length > 0) {
              // One decode for the call's new text values, then a
              // substring each; binary strLs (mode 3) come apart.
              const text = utf8.decode(wasm.part(handle, k, 0, "u8"));
              const isBinary = wasm.part(handle, k, 7, "u8").slice();
              // Each binary value copied once, from the column's bytes.
              const ranges = isBinary.length ? wasm.part(handle, k, 9, "u32").slice() : undefined;
              const bytes = isBinary.length ? wasm.part(handle, k, 8, "u8") : undefined;
              let from = 0;
              let b = 0;
              for (let i = 0; i < fresh.length; i++) {
                if (isBinary[i]) {
                  values.push(bytes!.slice(ranges![2 * b], ranges![2 * b + 1]));
                  b++;
                  continue;
                }
                values.push(text.substring(from, fresh[i]));
                from = fresh[i];
              }
            }
            const codes = wasm.part(handle, k, 5, "u32");
            if (column.kind === "dictionary" && mode === 2) {
              column.codes.set(codes, done);
              column.values = values as string[];
              continue;
            }
            // Mode 3: a strL column coded by strL, whose values may
            // repeat a text, so not a dictionary: a dictionary column
            // becomes a string column, as when one gives up.
            let target = column;
            if (target.kind === "dictionary") {
              const strings = new Array<string | Uint8Array>(count);
              for (let i = 0; i < done; i++) strings[i] = target.values[target.codes[i]];
              target = out[k] = { kind: "string", values: strings };
            }
            for (let i = 0; i < n; i++) {
              const value = values[codes[i]];
              if (typeof value === "string") {
                target.values[done + i] = value;
                continue;
              }
              // Each binary row its own bytes, as in a plain read, and
              // counted against the read's limit as those are.
              held += value.length;
              if (held > allowed) {
                throw dtaError("DTA_TOO_LARGE", `the strings of ${count} rows come to more than ${allowed} bytes, from a file of ${this.length}; read fewer rows, or set maxStringBytes`);
              }
              target.values[done + i] = value.slice();
            }
            continue;
          }
          // Plain from here on. A dictionary column that gave up becomes
          // a string column, its earlier rows expanded from their codes.
          let target = column;
          if (target.kind === "dictionary") {
            const strings = new Array<string | Uint8Array>(count);
            for (let i = 0; i < done; i++) strings[i] = target.values[target.codes[i]];
            target = out[k] = { kind: "string", values: strings };
          }
          // With binary rows, the column's bytes (text and binary);
          // else its text alone.
          held += wasm.part(handle, k, wasm.part(handle, k, 2, "u8")?.includes(1) ? 3 : 0, "u8").length;
          if (held > allowed) {
            throw dtaError("DTA_TOO_LARGE", `the strings of ${count} rows come to more than ${allowed} bytes, from a file of ${this.length}; read fewer rows, or set maxStringBytes`);
          }
          this.plainStrings(handle, k, n, target.values, done);
          if ("storedBytes" in target) (target as PreviewColumn).storedBytes.set(wasm.part(handle, k, 6, "u32"), done);
        }
        done += n;
      }
    } catch (e) {
      // A backstop: the module ends calls before a column's text passes
      // V8's longest string, but if a decode still cannot make one,
      // that is a value too large, not a bug.
      if (e instanceof RangeError && !("code" in e) && /string length/i.test(e.message)) {
        throw dtaError("DTA_TOO_LARGE", "a string is longer than JavaScript allows", e);
      }
      // A string column of more rows than a JavaScript array holds (about
      // 134 million in V8) fails as it fills.
      if (e instanceof RangeError && !("code" in e) && /array length/i.test(e.message)) {
        throw dtaError("DTA_TOO_LARGE", `${count} rows of strings are more than a JavaScript array holds; read fewer rows`, e);
      }
      throw e;
    } finally {
      wasm.readEnd(handle);
    }
    return out;
  }

  /** Put a call's plain string column `k` (`n` rows) into `values` from `at`. */
  private plainStrings(handle: number, k: number, n: number, values: (string | Uint8Array)[], at: number): void {
    const utf16 = wasm.part(handle, k, 1, "u32");
    // One decode for the call's text, then a substring per row.
    const text = utf8.decode(wasm.part(handle, k, 0, "u8"));
    const binary = wasm.part(handle, k, 2, "u8");
    if (!binary || !binary.includes(1)) {
      let from = 0;
      for (let i = 0; i < n; i++) {
        values[at + i] = text.substring(from, utf16[i]);
        from = utf16[i];
      }
      return;
    }
    // Binary rows come from the column's own bytes, by its byte ends.
    const flags = binary.slice();
    const bytes = wasm.part(handle, k, 3, "u8");
    const ends = wasm.part(handle, k, 4, "u32");
    let from = 0;
    for (let i = 0; i < n; i++) {
      values[at + i] = flags[i] ? bytes.slice(i === 0 ? 0 : ends[i - 1], ends[i]) : text.substring(from, utf16[i]);
      from = utf16[i];
    }
  }

  /** Rows as arrays of cells, one per variable asked for (default: all). */
  readRows(start: number, count: number, columns?: readonly (number | string)[]): Cell[][] {
    // readColumns takes a missing count as every row, but rows are then
    // made for `count`: readRows(0) gave none.
    if (typeof start !== "number" || typeof count !== "number") {
      throw dtaError("DTA_INVALID", `readRows takes a start row and a count, not ${describeArg(start)} and ${describeArg(count)}`, undefined, TypeError);
    }
    // Rows of no variables take no bytes, so the file does not bound how
    // many it claims; any other read's rows each take at least one.
    const cols = this.readColumns(columns ?? this.variables.map((_, i) => i), { start, count });
    if (cols.length === 0 && count > this.length) {
      throw dtaError("DTA_TOO_LARGE", `${count} rows of no variables are more than a file of ${this.length} bytes can hold`);
    }
    return cells(cols, count);
  }

  /**
   * The rows listed, in their order (repeats allowed), as `readRows`
   * gives them: a sorted or filtered page in a few module calls rather
   * than one per row. Consecutive rows are read together.
   */
  readRowsAt(rows: readonly number[], columns?: readonly (number | string)[]): Cell[][] {
    // Float64Array.from(5) is empty, so a number was read as no rows.
    if (!Array.isArray(rows) && typedArrayKind(rows) === undefined) {
      throw dtaError("DTA_INVALID", `rows must be an array of row numbers, not ${describeArg(rows)}`, undefined, TypeError);
    }
    const indices = columnIndices(columns ?? this.variables.map((_, i) => i), (c) => this.index(c));
    // Each checked as it is taken: Float64Array.from reads null as row 0.
    const at = Float64Array.from(rows, (r, i) => {
      if (!Number.isInteger(r) || r < 0 || r >= this.info.nobs) {
        // A Symbol cannot be put in a message.
        const shown = typeof r === "number" ? `row ${r}` : `row ${i} of the list (a ${typeof r})`;
        throw dtaError("DTA_OUT_OF_RANGE", `${shown} is outside 0 to ${this.info.nobs - 1}`, undefined, RangeError);
      }
      return r;
    });
    const cols = this.gather(indices, at.length, {}, (handle, done, n, flags, cap) =>
      wasm.readAt(handle, indices, at.subarray(done, done + n), flags, cap),
    );
    return cells(cols as Column[], at.length);
  }

  /** Release the file (and close it, if `openDtaFile` opened it by path). Further reads throw. */
  close(): void {
    if (this.handle !== 0) {
      if (this.generation === wasm.currentGeneration()) wasm.close(this.handle);
      unclosed.unregister(this);
      wasm.forget(this.read);
      this.handle = 0;
      this.onClose?.();
    }
  }

  /**
   * `close()`, so `using r = openDtaFile(path)` closes the reader at the
   * end of its block. A file descriptor the caller passed in stays open.
   */
  [Symbol.dispose](): void {
    this.close();
  }
}

/** Open a .dta file held in memory. */
export function openDta(bytes: Uint8Array, options: Options = {}): DtaReader {
  // Any realm's Uint8Array, and Node's Buffer, which is one.
  if (typedArrayKind(bytes) !== "Uint8Array") {
    throw dtaError("DTA_INVALID", `openDta takes a Uint8Array, not ${describeArg(bytes)}`, undefined, TypeError);
  }
  return new DtaReader(
    (into, offset) => {
      if (offset + into.length > bytes.length) throw new RangeError("read past the end of the file");
      into.set(bytes.subarray(offset, offset + into.length));
    },
    bytes.length,
    options,
  );
}

/** A variable to write. */
export interface WriteVariable {
  name: string;
  /**
   * Numbers, with `null`, a `Missing`, `NA` or a `taggedNa` for missing
   * values (`null` and `Missing` on every engine; `NA` and `taggedNa`
   * only where NaNs keep their payload as numbers, see `missingCode`),
   * or strings.
   * Strings become strN, or strL beyond 2045 bytes. A Uint8Array is a
   * binary strL, and makes the variable strL; it may sit among strings,
   * as `StringColumn.values` holds them.
   *
   * Also a column as `readColumns` returns it (`NumberColumn`,
   * `StringColumn`, `DictionaryColumn`), so what a reader read writes
   * back as it is; a `DictionaryColumn` is written as its strings. A
   * `BigIntColumn`, or a string column with nulls (both only from
   * Parquet files), is an error: convert those first.
   */
  values:
    | readonly (number | Missing | null)[]
    | readonly (string | Uint8Array)[]
    | Float64Array
    | TableColumn;
  /**
   * Storage type of a numeric variable; default double. `strL` makes a
   * string variable strL whatever its length.
   */
  type?: "byte" | "int" | "long" | "float" | "double" | "strL" | (string & {});
  /** Display format; default the storage type's. */
  format?: string;
  label?: string;
  /** Name of a value label set in `WriteDataset.valueLabels`. */
  valueLabels?: string;
}

/** A dataset to write: its variables, in order, and dataset-level metadata. */
export interface WriteDataset {
  variables: readonly WriteVariable[];
  /** Data label. */
  label?: string;
  /** Value label sets by name. */
  valueLabels?: Readonly<Record<string, ValueLabels>>;
  notes?: readonly string[];
  /**
   * The file's timestamp: a Date, or text written as given (such as
   * `info.timestamp` of a file read); default now.
   */
  timestamp?: Date | string;
  /**
   * Characteristics, as `characteristics()` reads them. Those of
   * variables not written are left out, and so are `_dta` notes
   * (`note0`, `note1`, ...): `notes` gives those.
   */
  characteristics?: readonly Characteristic[];
  /**
   * Names of the variables the data is sorted by, as `info.sortedBy`.
   * Only the leading names among the variables written are kept: data
   * sorted by a, b and c is still sorted by a without b, but not by a and c.
   * The list also ends at the first name whose order the rows break.
   */
  sortedBy?: readonly string[];
}

/** The longest strN, in bytes; a longer text makes its variable strL. */
const STRN_MAX = 2045;
const STORAGE = { byte: 0, int: 1, long: 2, float: 3, double: 4 } as const;
/** A numeric storage type's code, or undefined: only STORAGE's own keys, not "constructor" and the like. */
const storageCode = (type: string | undefined): number | undefined => {
  const name = type ?? "double";
  return Object.hasOwn(STORAGE, name) ? STORAGE[name as keyof typeof STORAGE] : undefined;
};
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
/**
 * Whether `x` is a typed array of `type` (such as Float64Array) of any
 * realm, where instanceof sees only this one's, whatever its own
 * Symbol.toStringTag.
 */
const isA = (x: unknown, type: string): boolean => typedArrayKind(x) === type;
/** Whether `x` is a Map or Set of any realm, whatever its Symbol.toStringTag: by the internal slot the methods check. */
const isMapOrSet = (x: unknown): boolean => {
  for (const has of [Map.prototype.has, Set.prototype.has]) {
    try {
      has.call(x, undefined);
      return true;
    } catch {
      // Not this kind.
    }
  }
  return false;
};
const isBytes = (x: unknown): x is Uint8Array => isA(x, "Uint8Array");
const isText = (x: unknown): x is string | Uint8Array => typeof x === "string" || isBytes(x);

/**
 * Write a .dta file (release 118), handing its bytes to `sink` in order.
 * Each piece is the sink's to keep, and it must take the whole of it:
 * what it returns is ignored, so one that calls `fs.writeSync`, which may
 * write only part, must call it until the piece is done. A value that
 * does not fit its storage type is an error.
 */
export function writeDtaTo(data: WriteDataset, sink: (bytes: Uint8Array) => void): void {
  writeViews(data, (bytes) => sink(bytes.slice()));
}

/**
 * `writeDtaTo`, but each piece is a view of module memory that the next
 * one reuses: for a sink that is done with a piece when it returns, as
 * writeDtaFile's, which a copy of each made a fifth slower.
 */
function writeViews(data: WriteDataset, sink: (bytes: Uint8Array) => void): void {
  // Fields cross into the module separated by NULs, so none may hold one.
  const field = (text: string | undefined, what: string): string => {
    if (text != null && typeof text !== "string") throw dtaError("DTA_INVALID", `${what} must be a string, not ${describeArg(text)}`, undefined, TypeError);
    if (text?.includes("\0")) throw dtaError("DTA_INVALID", `${what} contains a NUL`, undefined, TypeError);
    if (text != null && !wellFormed(text)) throw dtaError("DTA_INVALID", `${what} holds half a UTF-16 surrogate pair`, undefined, TypeError);
    return text ?? "";
  };
  // Plain JavaScript callers can pass anything: each part has its shape
  // checked here, so a wrong one is DTA_INVALID rather than a TypeError
  // from deep inside, or (a string for sortedBy) read as something else.
  const invalid = (what: string, x: unknown): never => {
    throw dtaError("DTA_INVALID", `${what}, not ${describeArg(x)}`, undefined, TypeError);
  };
  if (!isObject(data)) invalid("the dataset must be an object", data);
  // Each variable's values are copied as soon as they are read, then
  // its other fields read once, before anything else the caller gave is
  // read: a getter can then change nothing already read (the row count,
  // a column checked, or rows not yet copied).
  const given = data.variables;
  if (!Array.isArray(given)) invalid("variables must be an array", given);
  const variables: DtaVariable[] = [];
  // Index loops, not forEach, which skips an array's holes.
  for (let i = 0, n = given.length; i < n; i++) {
    const v = given[i];
    if (!isObject(v)) invalid(`variable ${i + 1} must be an object`, v);
    const values = copyValues(v.values) as WriteVariable["values"];
    const { name, type, format, label, valueLabels } = v;
    if (typeof name !== "string") invalid(`variable ${i + 1}'s name must be a string`, name);
    if (!isObject(values)) invalid(`${name}'s values must be an array or a column`, values);
    variables.push(asDtaVariable({ name, values, type, format, label, valueLabels }));
  }
  // The dataset's own fields, each read once, after the variables.
  const { notes: givenNotes, characteristics: givenChars, sortedBy: givenSort, valueLabels: labelSets, label: dataLabel, timestamp } = data;
  const lists = { notes: givenNotes, characteristics: givenChars, sortedBy: givenSort };
  for (const [key, list] of Object.entries(lists)) {
    if (list != null && !Array.isArray(list)) invalid(`${key} must be an array`, list);
  }
  // A Map or Set of Maps has no entries as an object, so its sets were
  // dropped; an array's were named by their positions.
  if (labelSets != null && (!isObject(labelSets) || isMapOrSet(labelSets) || Array.isArray(labelSets))) {
    invalid("valueLabels must be an object of Maps", labelSets);
  }
  // Array.from, not map, which skips holes.
  const characteristics = Array.from(snapshot(givenChars ?? []), (c, i) => {
    if (!isObject(c)) invalid(`characteristic ${i + 1} must be an object`, c);
    const { variable, name, value } = c;
    return { variable, name, value };
  });
  warnReserved(variables.map((v) => v.name));
  // A view's rows as it was made: one whose resizable buffer has since
  // shrunk shows none, and is then refused below, not written empty.
  const nobs = variables[0] ? (viewRows.get(variables[0].values as Float64Array)?.rows ?? variables[0].values.length) : 0;
  const parts: wasm.WritePart[] = variables.map((v) => {
    // Here and again after the notes: a change one getter makes and a
    // later one undoes is still a change.
    lengthChecked(v);
    if (v.values.length !== nobs) throw dtaError("DTA_INVALID", `${v.name} has ${v.values.length} values, not ${nobs}`, undefined, RangeError);
    // Read once: a getter could give the check and the file different sets.
    const labelSet = field(v.valueLabels, `the value label set of ${v.name}`);
    const meta = [
      field(v.name, "a variable name"),
      field(v.format, `the format of ${v.name}`),
      field(v.label, `the label of ${v.name}`),
      labelSet,
    ].join("\0");
    if (isA(v.values, "Float64Array")) {
      const values = v.values as Float64Array;
      const storage = storageCode(v.type);
      if (storage === undefined) throw dtaError("DTA_INVALID", `${v.name}: a Float64Array cannot be ${v.type}`, undefined, TypeError);
      // The codes are taken from the values as copied into the module:
      // a getter run after this point could change the array.
      const name = v.name;
      const missing = (copied: Float64Array) => {
        const codes = codesOf(copied);
        untaggedNaNs(name, copied, codes);
        return codes;
      };
      return { kind: "numbers", meta, storage, values, missing };
    }
    // A variable read (`{ ...variable, values: column }`) has its strN type.
    const textType = v.type === "string" || /^str[0-9]+$/.test(v.type ?? "");
    if (v.type === "strL" || textType || (v.type === undefined && v.values.some(isText))) {
      // A loop, not `every`, which skips an array's holes.
      let strL = v.type === "strL";
      let long = false;
      for (let i = 0; i < v.values.length; i++) {
        const x = v.values[i];
        if (!isText(x)) throw dtaError("DTA_INVALID", `${v.name} mixes strings and numbers`, undefined, TypeError);
        if (typeof x !== "string") strL = true;
        else if (x.length > STRN_MAX) long = true;
      }
      // R reads a string's labels as none, and its save drops them.
      if (labelSet) throw dtaError("DTA_INVALID", `${v.name} has value labels, which a .dta file holds only on numbers`, undefined, TypeError);
      const values = v.values as readonly (string | Uint8Array)[];
      // Repeated strLs go in once each, with a code per row: also where
      // no type says strL but a text too long for strN will make it one.
      const coded = strL || long ? codeTexts(values) : undefined;
      const texts = coded?.texts ?? values;
      const binary = strL ? Uint8Array.from(texts, (x) => (isBytes(x) ? 1 : 0)) : undefined;
      const packed = packTexts(texts, v.name, coded && ((code) => coded.codes.indexOf(code)));
      return { kind: "strings", meta, ...packed, binary, codes: coded?.codes };
    }
    const storage = storageCode(v.type);
    if (storage === undefined) throw dtaError("DTA_INVALID", `${v.name}: unknown type ${v.type}`, undefined, TypeError);
    if (v.values.some(isText)) throw dtaError("DTA_INVALID", `${v.name} is ${v.type} but holds strings`, undefined, TypeError);
    const packed = packNumbers(v.values as readonly (number | Missing | null)[], v.name);
    untaggedNaNs(v.name, v.values as readonly unknown[], packed.missing);
    return { kind: "numbers", meta, storage, ...packed };
  });
  for (const [name, labels] of Object.entries(labelSets ?? {})) {
    field(name, "a value label set name");
    // A Map from any realm; Map's own entries() refuses anything else.
    let entries: [unknown, unknown][] = [];
    try {
      entries = [...Map.prototype.entries.call(labels)];
    } catch {
      invalid(`value label set ${name} must be a Map`, labels);
    }
    const keys = entries.map((e) => e[0]) as (number | Missing | null)[];
    const labelTexts = entries.map((e) => e[1]) as string[];
    if (!labelTexts.every((t) => typeof t === "string")) {
      throw dtaError("DTA_INVALID", `value label set ${name} has a label that is not a string`, undefined, TypeError);
    }
    const { bytes: texts, ends } = packTexts(labelTexts, `value label set ${name}`);
    parts.push({ kind: "labels", name, ...packNumbers(keys, `value label set ${name}`), texts, ends });
  }
  const names = variables.map((v) => v.name);
  const kept = new Set([...names, "_dta"]);
  const chars = characteristics.filter(
    (c) => kept.has(c.variable) && !(c.variable === "_dta" && /^note(0|[1-9][0-9]*)$/.test(c.name)),
  );
  if (chars.length) {
    const text = chars
      .flatMap((c) => [
        field(c.variable, "a characteristic's variable"),
        field(c.name, "a characteristic's name"),
        field(c.value, `characteristic ${c.variable}[${c.name}]`),
      ])
      .join("\0");
    parts.push({ kind: "characteristics", text });
  }
  const sorted: number[] = [];
  // Each name read as the loop reaches it: names past the first one not
  // written are never read.
  const sortList = givenSort ?? [];
  for (let k = 0, n = sortList.length; k < n; k++) {
    const i = names.indexOf(sortList[k]);
    if (i < 0) break;
    sorted.push(i);
  }
  if (sorted.length) parts.push({ kind: "sortOrder", indices: Uint32Array.from(sorted) });
  const t = timestamp ?? new Date();
  // A Date of any realm (not instanceof, which fails across them); an
  // invalid one was written as "NaN undefined NaN NaN:NaN".
  const time = (): number => {
    try {
      return Date.prototype.getTime.call(t);
    } catch {
      return NaN;
    }
  };
  if (typeof t !== "string" && Number.isNaN(time())) {
    throw dtaError("DTA_INVALID", "the timestamp must be a string or a valid Date", undefined, TypeError);
  }
  const pad = (n: number) => String(n).padStart(2, "0");
  const stamp =
    typeof t === "string"
      ? field(t, "the timestamp")
      : `${pad(dateField(t, "getDate"))} ${MONTHS[dateField(t, "getMonth")]} ${dateField(t, "getFullYear")} ${pad(dateField(t, "getHours"))}:${pad(dateField(t, "getMinutes"))}`;
  const notes = Array.from(snapshot(givenNotes ?? []), (n, i) => (typeof n === "string" ? field(n, "a note") : invalid(`note ${i + 1} must be a string`, n)));
  // After the last of the caller's getters (the notes'): an array grown,
  // shrunk or detached since its view was made is an error, as the
  // view's fixed length would hide growth.
  for (const v of variables) lengthChecked(v);
  wasm.write(nobs, parts, [field(dataLabel, "the data label"), stamp, ...notes], sink);
}
// For node.ts, which loads this bundle at run time: kept off the exports.
Object.defineProperty(writeDtaTo, Symbol.for("@jbearak/dta-parser/writeViews"), { value: writeViews });

/**
 * On an engine that clears NaN payloads, a NaN that is not a missing
 * value is most likely `NA` or a tagged NaN that lost its code on the
 * way (ADR 0047): say so, rather than only that NaN does not fit.
 */
function untaggedNaNs(name: string, values: ArrayLike<unknown>, missing: Uint8Array): void {
  if (NAN_PAYLOADS) return;
  for (let i = 0; i < missing.length; i++) {
    const x = values[i];
    if (missing[i] === 0 && typeof x === "number" && x !== x) {
      throw dtaError(
        "DTA_INVALID",
        `${name} row ${i + 1}: NaN is not a missing value: this JavaScript engine clears NaN payloads, so NA and tagged NaNs cannot pass as numbers; use null or MISSING values, or a column as read`,
        undefined,
        RangeError,
      );
    }
  }
}

/**
 * The indices of the columns asked for: an array, each of its places
 * (holes too, which map skips) looked up by `index`.
 */
function columnIndices(columns: readonly (number | string)[], index: (c: number | string) => number): number[] {
  if (!Array.isArray(columns)) {
    throw dtaError("DTA_INVALID", `columns must be an array of indices or names, not ${describeArg(columns)}`, undefined, TypeError);
  }
  return Array.from(columns, index);
}

const isObject = (x: unknown): x is object => typeof x === "object" && x !== null;

/** A caller's argument, for a message: its type, or its value if short. */
function describeArg(x: unknown): string {
  if (x === null) return "null";
  if (Array.isArray(x)) return "an array";
  if (typeof x === "string") return x.length <= 20 ? JSON.stringify(x) : "a string";
  if (typeof x === "number" || typeof x === "boolean" || typeof x === "undefined") return String(x);
  if (typeof x === "object") return `a ${Object.prototype.toString.call(x).slice(8, -1)}`;
  return `a ${typeof x}`;
}

/** The variable as `writeDtaTo` takes it: a column object as plain values. */
type DtaVariable = Omit<WriteVariable, "values"> & {
  values: readonly (number | Missing | null)[] | readonly (string | Uint8Array)[] | Float64Array;
};

// Words Stata reserves, which it cannot use as variable names (the list
// the R writer checks too), and str followed by digits.
const RESERVED = new Set(["_all", "_b", "byte", "_coef", "_cons", "double", "float", "if", "in", "int", "long", "_n", "_N", "_pi", "_pred", "_rc", "_skip", "strL", "using", "with"]);

/**
 * One warning naming the variables called by a word Stata reserves: the
 * file is still written, but Stata cannot use them until they are
 * renamed. A process warning (code `DTA_RESERVED_NAME`) in Node, else
 * `console.warn`.
 */
function warnReserved(names: readonly string[]): void {
  const reserved = names.filter((n) => RESERVED.has(n) || /^str[0-9]+$/.test(n));
  if (reserved.length === 0) return;
  const one = reserved.length === 1;
  const text = `${reserved.map((n) => JSON.stringify(n)).join(", ")} ${one ? "is a word" : "are words"} Stata reserves; rename ${one ? "it" : "them"} before using the file in Stata`;
  const proc = (globalThis as { process?: { emitWarning?: (w: string, o: { code: string }) => void } }).process;
  if (proc?.emitWarning) proc.emitWarning(text, { code: "DTA_RESERVED_NAME" });
  else console.warn(`DTA_RESERVED_NAME: ${text}`);
}

/**
 * A plain array's values, its length and each value read once, by
 * index. A tagged NaN becomes its missing value as it is read: the copy
 * could clear its payload (V8's optimized code stores NaNs as one NaN).
 */
function snapshot<T>(x: readonly T[]): T[] {
  const n = x.length;
  const out = new Array<unknown>(n);
  for (let i = 0; i < n; i++) {
    let e = x[i] as unknown;
    if (typeof e === "object" && e !== null) {
      // A binary strL's bytes, copied as read by the typed arrays' own
      // getters: a later row's getter could change them.
      if (isA(e, "Uint8Array")) e = typedBytes(e as Uint8Array).slice();
    } else if (e !== e) {
      const code = missingCode(e as number);
      if (code) e = missingValue(code);
    }
    out[i] = e;
  }
  return out as T[];
}

/** `v`, whose fields were read once, with plain-array values copied (see writeDtaTo). */
/**
 * A copy of a variable's values, made as they are read (see
 * writeDtaTo): a Float64Array's bytes by the typed arrays' own getters,
 * a plain array by `snapshot`, and a column's parts likewise, with a
 * dictionary's strings looked up. Anything else is left for
 * `asDtaVariable` to refuse.
 */
/** Each Float64Array view copyValues made: the array given, and its rows then. */
const viewRows = new WeakMap<Float64Array, { given: Float64Array; rows: number }>();

/** An error if `v`'s Float64Array was grown, shrunk or detached since copyValues made its view. */
function lengthChecked(v: { name: string; values: unknown }): void {
  const made = viewRows.get(v.values as Float64Array);
  if (made && (typedLength(made.given) !== made.rows || !attached(v.values as Float64Array))) {
    throw dtaError("DTA_INVALID", `${v.name} changed length during the write`, undefined, RangeError);
  }
}

/** Whether `x`'s buffer is still attached (a detached one has no bytes to view). */
function attached(x: Float64Array): boolean {
  try {
    typedBytes(x);
    return true;
  } catch {
    return false;
  }
}

function copyValues(x: unknown): unknown {
  // A plain view of the same bytes, by the typed arrays' own getters, so
  // a subclass's length is not taken for the rows. Not copied: values
  // the caller changes during the write may be written as changed (ADR
  // 0062); the module checks the length again as it copies them.
  if (isA(x, "Float64Array")) {
    const b = typedBytes(x as Float64Array);
    const view = new Float64Array(b.buffer, b.byteOffset, b.length / 8);
    viewRows.set(view, { given: x as Float64Array, rows: view.length });
    return view;
  }
  if (Array.isArray(x)) return snapshot(x as readonly unknown[]);
  if (!isObject(x) || typedArrayKind(x) !== undefined) return x;
  const c = x as TableColumn;
  const kind = c.kind;
  if (kind === "number") return { kind, values: copyValues(c.values) };
  if (kind !== "string" && kind !== "dictionary") return { kind };
  // Parquet's null strings, which a .dta file cannot hold.
  const missing = c.missing;
  const nulls = missing != null && (isA(missing, "Uint8Array") ? typedBytes(missing).includes(1) : Array.prototype.includes.call(missing, 1));
  if (kind === "string") {
    // A preview's values may be cut short (see PreviewColumn).
    return { kind, values: copyValues(c.values), nulls, preview: "storedBytes" in c };
  }
  const values = copyValues(c.values) as unknown[];
  const given = c.codes as unknown;
  const codes = isA(given, "Uint32Array") ? new Uint32Array(typedBytes(given as Uint32Array).slice().buffer) : (copyValues(given) as number[]);
  const strings = new Array<unknown>(codes.length);
  for (let i = 0; i < codes.length; i++) strings[i] = values[codes[i]];
  return { kind, values: strings, nulls };
}

/** A Date's field by Date's own method, which an instance's own cannot replace. */
function dateField(t: Date, method: "getDate" | "getMonth" | "getFullYear" | "getHours" | "getMinutes"): number {
  return Date.prototype[method].call(t);
}

/** `v`, whose values `copyValues` copied, in the terms writeDtaTo packs. */
function asDtaVariable(v: WriteVariable): DtaVariable {
  const x = v.values;
  const reject = (what: string): never => {
    throw dtaError("DTA_INVALID", `${v.name}: a .dta file cannot hold ${what}; convert the column first`, undefined, TypeError);
  };
  if (isA(x, "BigInt64Array") || isA(x, "BigUint64Array")) return reject("64-bit integers");
  if (isA(x, "Float64Array")) return v as DtaVariable;
  if (Array.isArray(x)) {
    if (x.some((e) => typeof e === "bigint")) reject("64-bit integers");
    return v as DtaVariable;
  }
  const c = x as unknown as { kind: string; values: DtaVariable["values"]; nulls?: boolean; preview?: boolean };
  switch (c.kind) {
    case "number":
      return { ...v, values: c.values };
    // A string column stays one with no rows to show it ("string").
    case "string":
      if (c.nulls) reject("a missing string");
      if (c.preview) reject("a preview's values, which may be cut short; read the column without maxStringBytes");
      return { ...v, type: v.type ?? "string", values: c.values };
    case "dictionary":
      if (c.nulls) reject("a missing string");
      return { ...v, type: v.type === "categorical" || v.type === undefined ? "string" : v.type, values: c.values };
    default:
      return reject("64-bit integers");
  }
}

/** Write a .dta file (release 118) into memory. */
export function writeDta(data: WriteDataset): Uint8Array {
  const chunks: Uint8Array[] = [];
  writeDtaTo(data, (bytes) => chunks.push(bytes));
  const out = new Uint8Array(chunks.reduce((n, c) => n + c.length, 0));
  let at = 0;
  for (const c of chunks) {
    out.set(c, at);
    at += c.length;
  }
  return out;
}
export { formatValue } from "./format-entry";

/** The first `count` rows of `cols` as arrays of cells. */
function cells(cols: Column[], count: number): Cell[][] {
  // Codes from the columns' bytes: a NaN loaded into a number may have
  // lost its payload (ADR 0047).
  const codes = cols.map((c) => (c.kind === "number" ? codesOf(c.values) : undefined));
  const rows: Cell[][] = [];
  for (let i = 0; i < count; i++) {
    rows.push(cols.map((c, k) => {
      if (c.kind === "string") return c.values[i];
      const code = codes[k]![i];
      return code ? missingValue(code) : c.values[i];
    }));
  }
  return rows;
}
