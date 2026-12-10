// @jbearak/dta-parser/node: read .dta files from disk.

import * as fs from "node:fs";
import * as nodePath from "node:path";
import { DtaReader, writeDtaTo, type Options, type WriteDataset } from "./index";
import { dtaError } from "./errors";

/**
 * Open a .dta file by path, or by a file descriptor the caller owns and
 * closes. Reads go through `fs.readSync` as they are needed, so the file
 * may be of any size, and an opened file can still be read after it is
 * unlinked.
 */
export function openDtaFile(file: string | number, options: Options = {}): DtaReader {
  const owned = typeof file === "string";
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
 * kept. A `path` that exists but is not a regular file is an error. A
 * replaced file keeps its permissions.
 */
export function writeDtaFile(path: string, data: WriteDataset): void {
  const dest = followLinks(path);
  let mode: number | undefined;
  try {
    const stat = fs.statSync(dest);
    if (!stat.isFile()) throw dtaError("DTA_INVALID", `${dest} exists and is not a regular file`, undefined, TypeError);
    mode = stat.mode & 0o7777;
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code !== "ENOENT") throw e;
  }
  const { fd, staged } = stagingFile(dest, mode !== undefined);
  let kept = false;
  try {
    try {
      writeDtaTo(data, (bytes) => {
        let done = 0;
        while (done < bytes.length) done += fs.writeSync(fd, bytes, done, bytes.length - done);
      });
    } finally {
      fs.closeSync(fd);
    }
    if (mode !== undefined) fs.chmodSync(staged, mode);
    fs.renameSync(staged, dest);
    kept = true;
  } finally {
    if (!kept) fs.rmSync(staged, { force: true });
  }
}

/** `path`, or the file the chain of symbolic links at `path` leads to (which need not exist). */
function followLinks(path: string): string {
  let at = path;
  for (let i = 0; i < 40; i++) {
    let target: string;
    try {
      if (!fs.lstatSync(at).isSymbolicLink()) return at;
      target = fs.readlinkSync(at);
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code === "ENOENT") return at;
      throw e;
    }
    at = nodePath.isAbsolute(target) ? target : nodePath.join(nodePath.dirname(at), target);
  }
  throw dtaError("DTA_IO", `${path}: too many levels of symbolic links`);
}

let staging = 0;

/**
 * A new file beside `dest` under a name no other file had (so not a link
 * someone left there): readable by its owner alone when it will replace a
 * file, whose permissions it takes at the end; else with a new file's.
 */
function stagingFile(dest: string, replacing: boolean): { fd: number; staged: string } {
  const dir = nodePath.dirname(dest);
  for (let i = 0; i < 100; i++) {
    const staged = nodePath.join(dir, `.${nodePath.basename(dest)}.${process.pid}-${staging++}.tmp`);
    try {
      return { fd: fs.openSync(staged, "wx", replacing ? 0o600 : 0o666), staged };
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code !== "EEXIST") throw e;
    }
  }
  throw dtaError("DTA_IO", `could not make a new file beside ${dest}`);
}
