import fs from 'node:fs';
import { build } from './build.js';

// Early preview support rebuilds when a source event arrives.
export async function watch(site, output, { onBuild = () => {}, onError = console.error } = {}) {
  async function rebuild() {
    try { onBuild(await build(site, output)); }
    catch (error) { onError(error); }
  }
  await rebuild();
  const watcher = fs.watch(site, { recursive: true }, () => { void rebuild(); });
  return { close() { watcher.close(); } };
}
