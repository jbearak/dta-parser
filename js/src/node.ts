// @jbearak/dta-parser/node: read .dta files from disk.

import * as fs from "node:fs";
import * as nodePath from "node:path";
import { DtaReader, writeDtaTo, type Options, type WriteDataset } from "./index";
import { dtaError } from "./errors";

// writeDtaTo without its copy of each piece, which writeAll is done with
// when it returns (see index.ts).
const writeViews = (writeDtaTo as unknown as Record<symbol, typeof writeDtaTo>)[Symbol.for("@jbearak/dta-parser/writeViews")];

/**
 * Open a .dta file by path, or by a file descriptor the caller owns and
 * closes. Reads go through `fs.readSync` as they are needed, so the file
 * may be of any size, and an opened file can still be read after it is
 * unlinked.
 */
export function openDtaFile(file: string | number, options: Options = {}): DtaReader {
  const owned = typeof file === "string";
  if (owned) wellFormed(file);
  const fd = owned ? fs.openSync(file, "r") : file;
  try {
    const length = fs.fstatSync(fd).size;
    const read = (into: Uint8Array, offset: number) => {
      let done = 0;
      while (done < into.length) {
        // Node rejects reads of 2 GiB or more, so take at most 1 GiB a time.
        const n = fs.readSync(fd, into, done, Math.min(into.length - done, 1 << 30), offset + done);
        if (n === 0) throw new RangeError("unexpected end of file");
        done += n;
      }
    };
    return new DtaReader(read, length, options, owned ? () => fs.closeSync(fd) : undefined);
  } catch (e) {
    if (owned) fs.closeSync(fd);
    throw e;
  }
}

/**
 * Write a .dta file (release 118) to `path`, streaming it to disk. The
 * file is written beside `path` and renamed over it once whole, so a
 * failed write leaves any file already there as it was. A symbolic link
 * at `path` is followed: the file it points to is replaced and the link
 * kept. A replaced file keeps its permissions. A destination that is not
 * a regular file (`/dev/null`, a pipe), or a file in a directory where no
 * other file can be made, is written in place, opened only once the data
 * has been checked. A directory is an error.
 */
export function writeDtaFile(path: string, data: WriteDataset): void {
  wellFormed(path);
  const dest = followLinks(path);
  let mode: number | undefined;
  try {
    const stat = fs.statSync(dest);
    if (stat.isDirectory()) throw dtaError("DTA_INVALID", `${dest} is a directory`, undefined, TypeError);
    if (!stat.isFile()) return writeInPlace(dest, data);
    // A file one may not write stays an error, as when it was opened
    // for writing, though the directory may take a new one.
    fs.closeSync(fs.openSync(dest, fs.constants.O_WRONLY));
    mode = stat.mode & 0o7777;
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code !== "ENOENT") throw e;
  }
  let made: { fd: number; staged: string };
  try {
    made = stagingFile(dest, mode !== undefined);
  } catch (e) {
    const code = (e as NodeJS.ErrnoException).code;
    if (mode !== undefined && (code === "EACCES" || code === "EPERM")) return writeInPlace(dest, data);
    throw e;
  }
  const { fd, staged } = made;
  let kept = false;
  try {
    try {
      writeViews(data, (bytes) => writeAll(fd, bytes));
      // On the open file, not its path: another name could be put there.
      if (mode !== undefined) fs.fchmodSync(fd, mode);
    } finally {
      fs.closeSync(fd);
    }
    fs.renameSync(staged, dest);
    kept = true;
  } finally {
    if (!kept) fs.rmSync(staged, { force: true });
  }
}

/**
 * A path with a lone surrogate (half a UTF-16 pair) is an error: Node
 * spells it as U+FFFD, the name of another file, which a write would
 * replace.
 */
function wellFormed(path: unknown): void {
  if (typeof path === "string" && !(path as string & { isWellFormed(): boolean }).isWellFormed()) {
    throw dtaError("DTA_INVALID", `${JSON.stringify(path)} holds half a UTF-16 surrogate pair, which names another file`, undefined, TypeError);
  }
}

function writeAll(fd: number, bytes: Uint8Array): void {
  let done = 0;
  while (done < bytes.length) done += fs.writeSync(fd, bytes, done, bytes.length - done);
}

/** Write to `dest` itself, opened at the first bytes: the data is checked before any are written. */
function writeInPlace(dest: string, data: WriteDataset): void {
  let fd: number | undefined;
  try {
    writeViews(data, (bytes) => writeAll((fd ??= fs.openSync(dest, "w")), bytes));
  } finally {
    if (fd !== undefined) fs.closeSync(fd);
  }
}

/** `path`, or the file the chain of symbolic links at `path` leads to (which need not exist). */
function followLinks(path: string): string {
  let at = path;
  for (let i = 0; i < 40; i++) {
    let target: string;
    try {
      if (!fs.lstatSync(at).isSymbolicLink()) return at;
      const raw = fs.readlinkSync(at, { encoding: "buffer" });
      target = raw.toString("utf8");
      // A target that is not UTF-8 would decode to another file's name.
      if (!Buffer.from(target, "utf8").equals(raw)) {
        throw dtaError("DTA_IO", `${at}: the link's target is not valid UTF-8`);
      }
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code === "ENOENT") return at;
      throw e;
    }
    at = nodePath.isAbsolute(target) ? target : beside(at, target);
  }
  throw dtaError("DTA_IO", `${path}: too many levels of symbolic links`);
}

/**
 * `name` in the directory of `path`: its basename replaced, so its
 * directory part stays as written. path.join would resolve `..` before
 * the links do, and turn Windows' `C:out.dta` (relative to the drive's
 * working directory) into one at the drive's root.
 */
function beside(path: string, name: string): string {
  // Trailing separators first: Windows may resolve `C:\dir\link\` as
  // the file link, whose basename would otherwise be cut short.
  const trimmed = path.replace(nodePath.sep === "\\" ? /[\\/]+$/ : /\/+$/, "");
  return trimmed.slice(0, trimmed.length - nodePath.basename(trimmed).length) + name;
}

let staging = 0;

/**
 * A new file beside `dest` under a name no other file had (so not a link
 * someone left there): readable by its owner alone when it will replace a
 * file, whose permissions it takes at the end; else with a new file's.
 */
function stagingFile(dest: string, replacing: boolean): { fd: number; staged: string } {
  for (let i = 0; i < 100; i++) {
    // Short, so it fits wherever the destination's own name does.
    // Never the destination's own name, in any case.
    const name = `.dta-${process.pid}-${staging++}.tmp`;
    if (name.toLowerCase() === nodePath.basename(dest).toLowerCase()) continue;
    const staged = beside(dest, name);
    try {
      return { fd: fs.openSync(staged, "wx", replacing ? 0o600 : 0o666), staged };
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code !== "EEXIST") throw e;
    }
  }
  throw dtaError("DTA_IO", `could not make a new file beside ${dest}`);
}
