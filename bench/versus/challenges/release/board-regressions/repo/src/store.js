import { existsSync, readFileSync, writeFileSync, renameSync, unlinkSync } from 'node:fs';
import { dirname, basename, join } from 'node:path';
import { randomBytes } from 'node:crypto';
import { Board } from './board.js';
import { integer } from './validation.js';

// FileStore provides a small local snapshot adapter for a single process. Its
// revision check detects a stale file observed before saving, but is not a
// cross-process lock; callers coordinating writers need an external lock.
export class FileStore {
  constructor(path, actor) {
    if (typeof path !== 'string' || !path) throw new Error('path required');
    this.path = path;
    this.actor = actor;
  }

  read() {
    const board = new Board();
    if (existsSync(this.path)) {
      const document = JSON.parse(readFileSync(this.path, 'utf8'));
      board.restore(document, this.actor);
    }
    return board;
  }

  write(board, expected) {
    if (expected !== undefined) {
      integer(expected, 'expected revision', 0, Number.MAX_SAFE_INTEGER);
      const disk = this.read();
      if (disk.revision !== expected) throw new Error('revision conflict');
    }
    const document = board.save(this.actor);
    const temp = join(dirname(this.path), `.${basename(this.path)}.${randomBytes(8).toString('hex')}.tmp`);
    try {
      writeFileSync(temp, JSON.stringify(document, null, 2) + '\n', {flag: 'wx'});
      renameSync(temp, this.path);
    } catch (error) {
      try { unlinkSync(temp); } catch {}
      throw error;
    }
    return document.revision;
  }
}
