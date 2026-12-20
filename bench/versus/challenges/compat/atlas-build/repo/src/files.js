import fs from 'node:fs/promises';
import path from 'node:path';
import crypto from 'node:crypto';

export const slash = value => value.split(path.sep).join('/');

// v1 pages and assets were all immediate children of their folders.
export async function walk(root, prefix = '') {
  let entries;
  try { entries = await fs.readdir(path.join(root, prefix), { withFileTypes: true }); }
  catch (e) { if (e.code === 'ENOENT') return []; throw e; }
  return entries.filter(entry => entry.isFile()).map(entry => path.posix.join(prefix, entry.name)).sort();
}

export function within(root, relative) {
  if (path.isAbsolute(relative)) throw new Error(`absolute path: ${relative}`);
  const full = path.resolve(root, relative);
  if (full !== root && !full.startsWith(root + path.sep)) throw new Error(`path escapes site: ${relative}`);
  return full;
}

export async function read(root, rel) {
  return fs.readFile(within(root, rel));
}
export const digest = bytes => crypto.createHash('sha256').update(bytes).digest('hex');
