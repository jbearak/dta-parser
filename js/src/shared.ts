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
export function packTexts(texts: readonly (string | Uint8Array)[], what: string): { bytes: Uint8Array; ends: Uint32Array } {
  return packTextsBy(texts.length, (i) => texts[i], what);
}

/**
 * `packTexts` of the `n` values `get` gives, so a caller need not copy a
 * column into an array first. A string with half a UTF-16 surrogate pair
 * is an error: the encoder would write it as U+FFFD.
 */
export function packTextsBy(n: number, get: (i: number) => string | Uint8Array, what: string): { bytes: Uint8Array; ends: Uint32Array } {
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
          if (!wellFormed(t)) throw dtaError("DTA_INVALID", `${what} holds half a UTF-16 surrogate pair in row ${i + 1}`, undefined, TypeError);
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
  for (let from = 0; from < n; from += JOIN_ROWS) {
    const to = Math.min(n, from + JOIN_ROWS);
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

/**
 * Numbers and their missing codes, as the module takes them. Anything
 * else (a boolean, a Date, a hole, an object without a missing value's
 * name) is an error naming `what`, not a silent 0.
 */
export function packNumbers(values: readonly (number | Missing | null)[], what: string): { values: Float64Array; missing: Uint8Array } {
  // The length is taken once: a getter that shortens the array leaves
  // a hole, which is an error, not a row of 0.
  const n = values.length;
  const out = { values: new Float64Array(n), missing: new Uint8Array(n) };
  for (let i = 0; i < n; i++) {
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
