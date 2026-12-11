// Display formats: render a cell as its variable's %-format says.

import { missingCode } from "./tagged";
import { missingValue, typedArrayKind, type Cell, type Missing, type ValueLabels } from "./values";

const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAY_MS = 86_400_000;

const NUMBER = /^%(-|~)?(0)?(\d+)?(?:\.(\d+))?([fge])(c)?$/;
const STRING = /^%(-|~)?(\d+)?s$/;
const TIME = /^%(-)?t?([cCdwmqhy])(.*)$/;

/**
 * Render a cell for display, from its display format: `%9.2f`,
 * `%12.0gc`, `%10.3e`, `%td`, `%tc`, `%tm` and so on.
 *
 * - With `labels`, a labelled value shows its label.
 * - A missing value shows as `.`, `.a`, ... (or its label). A number
 *   that is a tagged NaN shows its letter only where numbers keep NaN
 *   payloads (V8); on Bun and in Safari any NaN shows as `.`, so pass a
 *   `readRows` cell there (ADR 0047).
 * - `%g` shows the number as R prints it, trailing zeros dropped, in
 *   fixed notation unless scientific is narrower (0.5, 0.3333333,
 *   123456789012, 1e-05). `%w.dg` shows `d` significant digits. `%w.0g`
 *   shows `w - 2`, its width less a sign and a decimal point, but at
 *   least 7 and at most 15 (the most a double holds): 7 for `%9.0g` and
 *   narrower, 8 for `%10.0g`, 10 for `%12.0g`, 15 for `%17.0g` and
 *   wider (ADR 0045). A format that is not `%f`, `%e`, `%g` or a date
 *   shows 7.
 * - `%f` and `%e` keep their decimals, and a trailing `c` adds commas.
 * - The width does nothing else: the text is not padded or aligned, and
 *   may be longer than the width.
 * - `%td` (and the older `%d`) shows as R shows a Date (`2022-10-31`),
 *   and `%tc` and `%tC` as a POSIXct in UTC (`2022-10-31 13:05:09`),
 *   whatever their mask. `%tC`'s leap seconds are not counted.
 * - `%tw`, `%tm`, `%tq`, `%th` and `%ty` show as `1960w1`, `2023m2`,
 *   `1959q4`, `1961h2` and `2024`, or by their mask: `CC`, `YY`, `NN`,
 *   `nn`, `Mon`, `mon`, `Month`, `month`, `WW`, `ww`, `q` and `h`; `_` is
 *   a space, `!x` a literal `x`, and any other character is copied.
 *   Pieces a unit lacks (the day of a %tm) are left out.
 *
 * A date outside JavaScript's date range, or a format asking for more
 * digits than JavaScript can show, falls back to the plain number (as
 * `%g` shows it). `formatValue` never throws.
 */
export function formatValue(cell: Cell, format: string, labels?: ValueLabels): string {
  // A number that is `.` or a tagged `.a` to `.z` shows as that missing value.
  if (typeof cell === "number" && cell !== cell) {
    const code = missingCode(cell);
    if (code) cell = missingValue(code);
  }
  const key = typeof cell === "object" && cell !== null && "missing" in cell ? cell : typeof cell === "number" ? cell : undefined;
  if (labels && key !== undefined) {
    // A lookup that throws leaves the value unlabelled: formatValue never throws.
    try {
      if (labels.has(key)) return String(labels.get(key));
      // A missing value that is not the same object as the map's key (the
      // two were copied apart, by postMessage say, or come from another
      // bundle of the package): match it by name.
      if (typeof key === "object") {
        const own = byName(labels).get(key.missing);
        if (own !== undefined) return String(labels.get(own));
      }
    } catch {
      // Formatted as if unlabelled.
    }
  }
  if (typeof cell === "string") return cell;
  // Bytes of any realm, where instanceof sees only this one's.
  if (typedArrayKind(cell) === "Uint8Array") {
    return `<${(cell as Uint8Array).length} bytes>`;
  }
  // null, undefined or another object a caller passed as a cell: shown
  // as missing, since formatValue never throws.
  if (typeof cell !== "number") {
    const name = (cell as { missing?: unknown } | null | undefined)?.missing;
    return typeof name === "string" && /^\.[a-z]?$/.test(name) ? name : ".";
  }
  if (!Number.isFinite(cell)) return ".";
  try {
    return formatter(format)(cell);
  } catch {
    return general(cell);
  }
}

/** Each format string's formatter, parsed once (a few hundred at most in practice). */
const formatters = new Map<string, (v: number) => string>();

function formatter(format: string): (v: number) => string {
  let f = formatters.get(format);
  if (!f) {
    f = compile(format);
    if (formatters.size < 1000) formatters.set(format, f);
  }
  return f;
}

function compile(format: string): (v: number) => string {
  const time = TIME.exec(format);
  if (time && (format.startsWith("%t") || format.startsWith("%-t"))) {
    const [, , unit, mask] = time;
    return (v) => formatTime(v, unit, mask);
  }
  // The older %d formats show as %td does, left-aligned (%-d) too.
  if (format.startsWith("%d") || format.startsWith("%-d")) return (v) => formatTime(v, "d", "");
  const num = NUMBER.exec(format);
  if (!num) return (v) => general(v);
  const digits = num[4] === undefined ? undefined : Number(num[4]);
  let plain: (v: number) => string;
  if (num[5] === "f") plain = (v) => fixed(v, digits ?? 0);
  else if (num[5] === "e") plain = (v) => exponential(v, digits ?? 0);
  else {
    // %w.0g (and %wg) takes its digits from its width.
    const significant = digits || widthDigits(num[3] === undefined ? 0 : Number(num[3]));
    plain = (v) => general(v, significant);
  }
  return num[6] ? (v) => commas(plain(v)) : plain;
}

/**
 * Each label map's own missing-value keys, by name, and the map's size
 * when they were found. The text is looked up in the map each time, so an
 * edited label shows at once; a key deleted, replaced or added (the size
 * changes, or a key found is gone) has the keys found again.
 */
const missingKeys = new WeakMap<ValueLabels, { size: number; keys: Map<string, Missing> }>();

function byName(labels: ValueLabels): Map<string, Missing> {
  let view = missingKeys.get(labels);
  if (!view || view.size !== labels.size || ![...view.keys.values()].every((k) => labels.has(k))) {
    const keys = new Map<string, Missing>();
    for (const k of labels.keys()) if (typeof k === "object" && k !== null && "missing" in k) keys.set(k.missing, k);
    view = { size: labels.size, keys };
    missingKeys.set(labels, view);
  }
  return view.keys;
}

/** The significant digits `general` shows when no format says otherwise: R's. */
const DIGITS = 7;
/** The most significant digits a double holds exactly enough to give back. */
const DOUBLE_DIGITS = 15;

/**
 * The significant digits a `%w.0g` format shows: its width less two, for
 * a sign and a decimal point. Never fewer than 7, so `%9.0g` (a float's
 * usual format) and narrower formats show what R shows by default, and
 * never more than 15: past that the digits are the double's binary
 * rounding, not the data's (0.1 + 0.7 is 0.7999999999999999 at 16 and
 * 0.1 + 0.2 is 0.30000000000000004 at 17).
 */
function widthDigits(width: number): number {
  return Math.min(DOUBLE_DIGITS, Math.max(DIGITS, width - 2));
}

/**
 * A number as R prints it: `digits` significant digits at most (trailing
 * zeros dropped), in fixed notation unless scientific is narrower.
 */
function general(v: number, digits = DIGITS): string {
  if (v === 0) return "0";
  if (Number.isInteger(v) && Math.abs(v) < 1e15 && digits <= 101) {
    // Fast path: an integer whose significant digits fit needs no rounding.
    const text = String(v);
    const neg = v < 0 ? 1 : 0;
    let nsig = text.length - neg;
    while (text.charCodeAt(neg + nsig - 1) === 48) nsig--;
    if (nsig <= digits) {
      const e10 = text.length - neg - 1;
      if (text.length <= neg + (nsig > 1 ? nsig + 1 : 1) + 4) return text;
      const lead = text.slice(neg, neg + 1) + (nsig > 1 ? `.${text.slice(neg + 1, neg + nsig)}` : "");
      return `${neg ? "-" : ""}${lead}e+${pad(e10)}`;
    }
  }
  const [mantissa, power] = v.toExponential(digits - 1).split("e");
  const sig = trimZeros(mantissa);
  const nsig = sig.replace(/[-.]/g, "").length;
  const e10 = Number(power);
  const neg = v < 0 ? 1 : 0;
  const decimals = Math.max(0, nsig - e10 - 1);
  const fixedWidth = neg + Math.max(1, e10 + 1) + (decimals > 0 ? decimals + 1 : 0);
  const sciWidth = neg + (nsig > 1 ? nsig + 1 : 1) + (Math.abs(e10) >= 100 ? 5 : 4);
  if (fixedWidth <= sciWidth) return fixed(v, decimals);
  return `${sig}e${e10 < 0 ? "-" : "+"}${pad(Math.abs(e10))}`;
}

/** `v` in fixed notation with `decimals` places, as R's sprintf("%.*f") writes it. */
function fixed(v: number, decimals: number): string {
  // toFixed switches to e+21 notation from 1e21; such a double is a
  // whole number, which BigInt writes out in full.
  // Past 100 places toFixed throws, and formatValue falls back as for
  // smaller numbers.
  if (Math.abs(v) < 1e21 || !Number.isFinite(v) || decimals > 100) return v.toFixed(decimals);
  const whole = BigInt(v).toString();
  return decimals > 0 ? `${whole}.${"0".repeat(decimals)}` : whole;
}

function exponential(v: number, digits: number): string {
  // JavaScript writes e+5; Stata writes e+05.
  return v.toExponential(digits).replace(/e([+-])(\d)$/, "e$10$2");
}

function trimZeros(s: string): string {
  return s.includes(".") ? s.replace(/0+$/, "").replace(/\.$/, "") : s;
}

function commas(s: string): string {
  const [int, frac] = s.split(".");
  if (/e/.test(s)) return s;
  const grouped = int.replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  return frac === undefined ? grouped : `${grouped}.${frac}`;
}

const pad = (n: number, width = 2) => String(n).padStart(width, "0");

/** The pieces of a date a mask can show; units without them leave them out. */
interface When {
  year: number;
  month?: number; // 0 to 11
  day?: number;
  hour?: number;
  minute?: number;
  second?: number;
  ms?: number;
  quarter?: number;
  half?: number;
  week?: number;
}

/** JavaScript's date range, in days either side of 1970. */
const MAX_DAYS = 100_000_000;

function formatTime(v: number, unit: string, mask: string): string {
  // Weeks, months, quarters, halves and years as far from 1960 as a
  // JavaScript Date reaches; past that, the plain number.
  if (unit !== "d" && unit !== "c" && unit !== "C" && !(Math.abs(v) <= 52 * 300_000)) throw new RangeError("date out of range");
  const year = (per: number) => 1960 + Math.floor(Math.floor(v) / per);
  switch (unit) {
    // Days and times show as R shows a Date or POSIXct, whatever their
    // mask.
    case "d":
      return iso(civil(Math.floor(v)));
    case "c":
    case "C": {
      // Whole milliseconds, as pandas reads them.
      const ms = Math.floor(v);
      // The range ends at a millisecond, not at the end of its last day.
      if (!(Math.abs(ms - 3653 * DAY_MS) <= MAX_DAYS * DAY_MS)) throw new RangeError("time out of range");
      const days = Math.floor(ms / DAY_MS);
      const w = civil(days);
      let rest = ms - days * DAY_MS;
      w.hour = Math.floor(rest / 3_600_000);
      rest -= w.hour * 3_600_000;
      w.minute = Math.floor(rest / 60_000);
      rest -= w.minute * 60_000;
      w.second = Math.floor(rest / 1000);
      return `${iso(w)} ${pad(w.hour)}:${pad(w.minute)}:${pad(w.second)}`;
    }
    case "w":
      return render({ year: year(52), week: mod(v, 52) + 1 }, mask || "CCYY!www");
    case "m":
      return render({ year: year(12), month: mod(v, 12) }, mask || "CCYY!mnn");
    case "q":
      return render({ year: year(4), quarter: mod(v, 4) + 1 }, mask || "CCYY!qq");
    case "h":
      return render({ year: year(2), half: mod(v, 2) + 1 }, mask || "CCYY!hh");
    default:
      return render({ year: Math.floor(v) }, mask || "CCYY");
  }
}

/** `YYYY-MM-DD`, as R prints a Date (a negative year in 4 characters with its sign: `-001`). */
function iso(w: When): string {
  return `${w.year < 0 ? `-${pad(-w.year, 3)}` : pad(w.year, 4)}-${pad(w.month! + 1)}-${pad(w.day!)}`;
}

/**
 * The calendar date `days` after 1 January 1960 (the proleptic
 * Gregorian calendar, as JavaScript's Date uses), by the usual
 * days-to-civil arithmetic on 400-year eras. Throws outside the range a
 * JavaScript Date covers, so such values show as plain numbers.
 */
function civil(days: number): When {
  // MAX_DAYS counts from 1970, as JavaScript's Date does.
  if (!(Math.abs(days - 3653) <= MAX_DAYS)) throw new RangeError("date out of range");
  const z = days - 3653 + 719_468; // days since 0000-03-01
  const era = Math.floor(z / 146_097);
  const doe = z - era * 146_097;
  const yoe = Math.floor((doe - Math.floor(doe / 1460) + Math.floor(doe / 36_524) - Math.floor(doe / 146_096)) / 365);
  const doy = doe - (365 * yoe + Math.floor(yoe / 4) - Math.floor(yoe / 100));
  const mp = Math.floor((5 * doy + 2) / 153);
  const day = doy - Math.floor((153 * mp + 2) / 5) + 1;
  const month = mp < 10 ? mp + 2 : mp - 10;
  return { year: yoe + era * 400 + (month < 2 ? 1 : 0), month, day };
}

function mod(a: number, b: number): number {
  return ((Math.floor(a) % b) + b) % b;
}

const MASK = /^(\.sss|\.ss|\.s|Month|month|Mon|mon|CC|YY|NN|nn|DD|dd|HH|hh|MM|SS|WW|ww|q|h|!.|_)/;

/** A mask split into pieces, once per mask: a piece name, or `=` and literal text. */
const compiled = new Map<string, string[]>();

function pieces(mask: string): string[] {
  let out = compiled.get(mask);
  if (out) return out;
  out = [];
  for (let rest = mask; rest.length > 0; ) {
    const m = MASK.exec(rest);
    const piece = !m ? `=${rest[0]}` : m[1].startsWith("!") ? `=${m[1][1]}` : m[1] === "_" ? "= " : m[1];
    out.push(piece);
    rest = rest.slice(m ? m[1].length : 1);
  }
  if (compiled.size < 1000) compiled.set(mask, out);
  return out;
}

function render(w: When, mask: string): string {
  // A negative year shows its sign once, before the century.
  const y = Math.abs(w.year);
  let out = "";
  for (const p of pieces(mask)) {
    switch (p) {
      case "CC": out += (w.year < 0 ? "-" : "") + pad(Math.floor(y / 100)); break;
      case "YY": out += pad(y % 100); break;
      case "NN": if (w.month !== undefined) out += pad(w.month + 1); break;
      case "nn": if (w.month !== undefined) out += String(w.month + 1); break;
      case "DD": if (w.day !== undefined) out += pad(w.day); break;
      case "dd": if (w.day !== undefined) out += String(w.day); break;
      case "Mon": if (w.month !== undefined) out += MONTHS[w.month].slice(0, 3); break;
      case "mon": if (w.month !== undefined) out += MONTHS[w.month].slice(0, 3).toLowerCase(); break;
      case "Month": if (w.month !== undefined) out += MONTHS[w.month]; break;
      case "month": if (w.month !== undefined) out += MONTHS[w.month].toLowerCase(); break;
      case "HH": if (w.hour !== undefined) out += pad(w.hour); break;
      case "hh": if (w.hour !== undefined) out += String(w.hour); break;
      case "MM": if (w.minute !== undefined) out += pad(w.minute); break;
      case "SS": if (w.second !== undefined) out += pad(w.second); break;
      case ".s": if (w.ms !== undefined) out += `.${Math.floor(w.ms / 100)}`; break;
      case ".ss": if (w.ms !== undefined) out += `.${pad(Math.floor(w.ms / 10))}`; break;
      case ".sss": if (w.ms !== undefined) out += `.${pad(w.ms, 3)}`; break;
      case "WW": if (w.week !== undefined) out += pad(w.week); break;
      case "ww": if (w.week !== undefined) out += String(w.week); break;
      case "q": if (w.quarter !== undefined) out += String(w.quarter); break;
      case "h": if (w.half !== undefined) out += String(w.half); break;
      default: out += p.slice(1);
    }
  }
  return out;
}
