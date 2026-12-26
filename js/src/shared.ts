// Helpers both writers use; nothing here is exported from the package.

import { dtaError } from "./errors";
import { missingCode } from "./tagged";
import { MISSING_NAMES, typedBytes, typedLength, type Missing } from "./values";

const encoder = new TextEncoder();

const isWellFormed = (String.prototype as { isWellFormed?: (this: string) => boolean }).isWellFormed;

/**
 * False for a string holding half a UTF-16 surrogate pair, which UTF-8
 * cannot hold. Browsers from before 2023 lack `isWellFormed`.
 */
export function wellFormed(s: string): boolean {
  if (isWellFormed) return isWellFormed.call(s);
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c < 0xd800 || c > 0xdfff) continue;
    // A high half followed by a low half is a pair; anything else is not.
    if (c > 0xdbff || i + 1 === s.length) return false;
    const d = s.charCodeAt(++i);
    if (d < 0xdc00 || d > 0xdfff) return false;
  }
  return true;
}

/**
 * UTF-8 bytes of `texts` (a Uint8Array as it is), end to end, with each
 * one's end offset. Encoded straight into one buffer, grown as needed: an
 * array per string cost about 100 bytes each, gigabytes for 10M strings.
 */
export function packTexts(
  texts: readonly (string | Uint8Array)[],
  what: string,
  rowOf?: (i: number) => number,
): { bytes: Uint8Array; ends: Uint32Array } {
  return packTextsBy(texts.length, (i) => texts[i], what, rowOf);
}

/**
 * The distinct texts of a column, in the order they first appear, and
 * each row's index among them; undefined for a column whose texts repeat
 * fewer than `REPEATS` times each on average, which is sent whole.
 */
export function codeTexts(texts: readonly (string | Uint8Array)[]): { texts: (string | Uint8Array)[]; codes: Uint32Array } | undefined {
  const n = texts.length;
  const most = Math.floor(n / REPEATS);
  // One row in 32 first, from 256 to 4,096 of them, so that a column of
  // distinct texts is not looked up only to find that out: runs of
  // neighbouring rows, at random places (the same ones every time). Runs
  // evenly spread would keep out of each other's way in texts that come
  // round in a cycle, and hardly meet one twice. A row with the text of
  // the row before it is not counted: pairs of rows would look like texts
  // that repeat all over the column.
  if (n >= 2048) {
    const runs = Math.min(Math.max(n >> 10, 8), 128);
    const seen = new Set<string | Uint8Array>();
    let drawn = 0;
    let random = 1;
    for (let k = 0; k < runs; k++) {
      random = (random * 48271) % 2147483647; // Park and Miller's generator
      const from = Math.floor((random / 2147483647) * (n - RUN));
      for (let i = from; i < from + RUN; i++) {
        if (i > from && texts[i] === texts[i - 1]) continue;
        seen.add(texts[i]);
        drawn++;
      }
    }
    // Rows drawn from `most` texts would show about this many of them,
    // and fewer from fewer texts. Rows sorted by their text show it by
    // how few there are to draw.
    const sorted = (drawn - runs) * REPEATS <= runs * RUN;
    if (!sorted && seen.size > most * (1 - Math.exp(-drawn / most))) return undefined;
  }
  const at = new Map<string | Uint8Array, number>();
  const distinct: (string | Uint8Array)[] = [];
  const codes = new Uint32Array(n);
  let long = 0;
  for (let i = 0; i < n; i++) {
    const t = texts[i];
    let code = at.get(t);
    if (code === undefined) {
      code = distinct.length;
      if (code >= most || (typeof t === "string" && t.length > HASHED && ++long > 256)) return undefined;
      at.set(t, code);
      distinct.push(t);
    }
    codes[i] = code;
  }
  return { texts: distinct, codes };
}
/** Rows per distinct text from which a column is sent as codes. */
const REPEATS = 8;
/** Neighbouring rows sampled together. */
const RUN = 32;
/** V8 hashes a longer string by its length alone, so each lookup compares it with every other of that length. */
const HASHED = 16383;

/**
 * `packTexts` of the `n` values `get` gives, so a caller need not copy a
 * column into an array first. A string with half a UTF-16 surrogate pair
 * is an error, naming row `rowOf(i)` for text `i` where the texts are not
 * one per row: the encoder would write it as U+FFFD.
 */
export function packTextsBy(
  n: number,
  get: (i: number) => string | Uint8Array,
  what: string,
  rowOf: (i: number) => number = (i) => i,
): { bytes: Uint8Array; ends: Uint32Array } {
  let size = 64;
  let strings = true;
  for (let i = 0; i < n; i++) {
    const t = get(i);
    if (typeof t === "string") size += t.length;
    else {
      size += typedLength(t);
      strings = false;
    }
  }
  let bytes = new Uint8Array(size);
  const ends = new Uint32Array(n);
  let at = 0;
  const room = (most: number) => {
    if (at + most <= bytes.length) return;
    const grown = new Uint8Array(Math.max(2 * bytes.length, at + most));
    grown.set(bytes.subarray(0, at));
    bytes = grown;
  };
  /** Rows `from` to `to` one at a time. */
  const each = (from: number, to: number) => {
    for (let i = from; i < to; i++) {
      const t = get(i);
      if (typeof t === "string") {
        // ASCII is copied a unit at a time, which is faster than a call
        // to the encoder per string; anything else goes to the encoder.
        const len = t.length;
        room(len);
        let j = 0;
        for (; j < len; j++) {
          const c = t.charCodeAt(j);
          if (c > 0x7f) break;
          bytes[at + j] = c;
        }
        if (j === len) at += len;
        else {
          if (!wellFormed(t)) throw dtaError("DTA_INVALID", `${what} holds half a UTF-16 surrogate pair in row ${rowOf(i) + 1}`, undefined, TypeError);
          // A UTF-16 unit is at most 3 bytes of UTF-8.
          room(3 * len);
          at += encoder.encodeInto(t, bytes.subarray(at)).written;
        }
      } else {
        // By the typed arrays' own getters: a subclass's `length` could
        // say fewer bytes than `set` copies.
        const b = typedBytes(t);
        room(b.length);
        bytes.set(b, at);
        at += b.length;
      }
      ends[i] = at;
    }
  };
  if (!strings || size - 64 < JOIN_LENGTH * n) {
    each(0, n);
    return { bytes: bytes.subarray(0, at), ends };
  }
  // Longer strings: a block of them joined and encoded in one call, which
  // is faster than a unit at a time. When the block's text is ASCII its
  // byte offsets are its strings' lengths; otherwise it is done again a
  // string at a time.
  let rows = JOIN_ROWS;
  if (size > JOIN_UNITS) {
    let longest = 1;
    for (let i = 0; i < n; i++) longest = Math.max(longest, (get(i) as string).length);
    rows = Math.min(rows, Math.max(1, Math.floor(JOIN_UNITS / longest)));
  }
  for (let from = 0; from < n; from += rows) {
    const to = Math.min(n, from + rows);
    const part = new Array<string>(to - from);
    for (let i = from; i < to; i++) part[i - from] = get(i) as string;
    const block = part.join("");
    const start = at;
    room(block.length);
    const done = encoder.encodeInto(block, bytes.subarray(at));
    if (done.read === block.length && done.written === block.length) {
      for (let i = from; i < to; i++) {
        at += part[i - from].length;
        ends[i] = at;
      }
    } else {
      at = start;
      each(from, to);
    }
  }
  return { bytes: bytes.subarray(0, at), ends };
}

/** Strings this long on average, or longer, are encoded a block at a time. */
const JOIN_LENGTH = 12;
const JOIN_ROWS = 1 << 16;
/** UTF-16 units a block of several strings holds at most, an eighth of the longest string V8 makes. */
const JOIN_UNITS = 1 << 26;

/**
 * Numbers and their missing codes, as the module takes them. Anything
 * else (a boolean, a Date, a hole, an object without a missing value's
 * name) is an error naming `what`, not a silent 0.
 */
export function packNumbers(values: readonly (number | Missing | null)[], what: string): { values: Float64Array; missing: Uint8Array } {
  const out = { values: new Float64Array(values.length), missing: new Uint8Array(values.length) };
  for (let i = 0; i < values.length; i++) {
    const v = values[i] as unknown;
    if (typeof v === "number") {
      const code = v === v ? 0 : missingCode(v);
      if (code) out.missing[i] = code;
      else out.values[i] = v;
    } else if (v === null) out.missing[i] = 1;
    else {
      const code = typeof v === "object" ? MISSING_NAMES.indexOf((v as Missing).missing) + 1 : 0;
      if (!code) throw dtaError("DTA_INVALID", `${what} holds ${describe(v)}, which is not a number, a missing value, or null`, undefined, TypeError);
      out.missing[i] = code;
    }
  }
  return out;
}


/** A short description of a value that is not a number, for errors. */
function describe(v: unknown): string {
  if (v === undefined) return "undefined";
  if (v instanceof Date) return "a Date";
  if (typeof v === "object") return "an object";
  return `a ${typeof v}`;
}
