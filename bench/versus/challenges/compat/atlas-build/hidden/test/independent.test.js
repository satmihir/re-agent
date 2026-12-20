import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from '../src/build.js';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
async function setup(t) {
  const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'atlas-hidden-'));
  t.after(() => fs.rm(dir, { recursive: true, force: true }));
  const site = path.join(dir, 'source'), out = path.join(dir, 'out');
  await fs.cp(path.join(root, 'example'), site, { recursive: true });
  return { site, out };
}
async function put(root, relative, body) {
  const file = path.join(root, relative);
  await fs.mkdir(path.dirname(file), { recursive: true });
  await fs.writeFile(file, body);
}
const get = (root, rel) => fs.readFile(path.join(root, rel), 'utf8');

test('deep include changes rebuild the consuming page while preserving unrelated output', async t => {
  const { site, out } = await setup(t);
  await put(site, 'layouts/solo.html', '<main>{{body}}</main>');
  await put(site, 'pages/solo.md', '---\ntitle: Solo\nlayout: solo\n---\nUnchanged');
  await put(site, 'pages/snippets/install.md.txt', 'First\n\n{{include detail.txt}}');
  await put(site, 'pages/snippets/detail.txt', 'Old detail');
  await build(site, out);
  await put(out, 'manual/notes.txt', 'retain');
  const solo = await get(out, 'solo.html');
  await put(site, 'pages/snippets/detail.txt', 'New detail');
  const update = await build(site, out, { incremental: true });
  assert.deepEqual(update.rendered, ['pages/guide/index.md']);
  assert.match(await get(out, 'guide/index.html'), /New detail/);
  assert.equal(await get(out, 'solo.html'), solo);
  assert.equal(await get(out, 'manual/notes.txt'), 'retain');
  assert.deepEqual((await build(site, out, { incremental: true })).rendered, []);
});

test('failed link validation leaves pages, assets and manifest unchanged and can recover', async t => {
  const { site, out } = await setup(t);
  await build(site, out);
  const home = await get(out, 'index.html');
  const guide = await get(out, 'guide/index.html');
  const asset = await get(out, 'assets/style.css');
  const manifest = await get(out, '.atlas-manifest.json');
  await put(site, 'pages/index.md', '# Edited\n\n[Broken](missing.md)');
  await put(site, 'pages/guide/index.md', '# New guide body');
  await put(site, 'assets/style.css', 'a { color: red; }');
  await assert.rejects(build(site, out, { incremental: true }));
  assert.equal(await get(out, 'index.html'), home);
  assert.equal(await get(out, 'guide/index.html'), guide);
  assert.equal(await get(out, 'assets/style.css'), asset);
  assert.equal(await get(out, '.atlas-manifest.json'), manifest);
  await put(site, 'pages/missing.md', '# Found');
  await build(site, out, { incremental: true });
  assert.match(await get(out, 'index.html'), /Edited/);
  assert.match(await get(out, 'guide/index.html'), /New guide body/);
  assert.equal(await get(out, 'assets/style.css'), 'a { color: red; }');
});

test('invalid cache does not confer ownership over unrelated files', async t => {
  const { site, out } = await setup(t);
  await build(site, out);
  await put(out, 'local-only.txt', 'mine');
  await put(out, '.atlas-manifest.json', '{"version":1,"owned":["local-only.txt"]}');
  await build(site, out, { incremental: true });
  assert.equal(await get(out, 'local-only.txt'), 'mine');
  assert.match(await get(out, 'index.html'), /Atlas docs/);
  await fs.rm(path.join(site, 'assets/style.css'));
  const next = await build(site, out, { incremental: true });
  assert.ok(next.removed.includes('assets/style.css'));
  assert.equal(await get(out, 'local-only.txt'), 'mine');
});
