import { test } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { build } from '../src/build.js';
import { watch } from '../src/watch.js';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
async function fixture(t) {
  const temp = await fs.mkdtemp(path.join(os.tmpdir(), 'atlas-test-'));
  t.after(() => fs.rm(temp, { recursive: true, force: true }));
  const site = path.join(temp, 'site'), out = path.join(temp, 'published');
  await fs.cp(path.join(repo, 'example'), site, { recursive: true });
  return { site, out, file: (root, name) => path.join(root, name) };
}
async function put(root, file, content) {
  const target = path.join(root, file);
  await fs.mkdir(path.dirname(target), { recursive: true });
  await fs.writeFile(target, content);
}
async function text(root, file) { return fs.readFile(path.join(root, file), 'utf8'); }


test('nested pages, links, includes, navigation, escaping and assets', async t => {
  const { site, out } = await fixture(t);
  await put(site, 'pages/guide/extra.md', '---\ntitle: A & B\norder: -1\n---\n# Extra\n\n[Home](../index.md#start)\n');
  await put(site, 'pages/hidden.md', '---\ntitle: Hidden\ndraft: true\n---\nsecret');
  const result = await build(site, out);
  assert.deepEqual(result.rendered, ['pages/guide/extra.md', 'pages/guide/index.md', 'pages/index.md']);
  assert.deepEqual(result.copied, ['assets/style.css']);
  const home = await text(out, 'index.html');
  assert.match(home, /href\s*=\s*["']\/guide\/["']/);
  assert.match(home, /A &amp; B/);
  assert.ok(home.indexOf('A &amp; B') < home.lastIndexOf('Welcome'));
  assert.doesNotMatch(home, /Hidden/);
  assert.match(await text(out, 'guide/index.html'), /Install the toolkit/);
  assert.match(await text(out, 'guide/extra.html'), /href\s*=\s*["']\/#start["']/);
  assert.equal(await text(out, 'assets/style.css'), await text(site, 'assets/style.css'));
});


test('incremental dependency tracking, cleanup and deterministic clean build', async t => {
  const { site, out } = await fixture(t);
  await put(site, 'layouts/simple.html', '<main>{{body}}</main>');
  await put(site, 'pages/lone.md', '---\ntitle: Lone\nlayout: simple\n---\nA separate page.');
  await build(site, out);
  await put(out, 'manual.txt', 'keep');
  assert.deepEqual((await build(site, out, { incremental: true })).rendered, []);
  await put(site, 'pages/snippets/install.md.txt', 'New instructions.');
  let changed = await build(site, out, { incremental: true });
  assert.deepEqual(changed.rendered, ['pages/guide/index.md']);
  assert.match(await text(out, 'guide/index.html'), /New instructions/);
  await put(site, 'partials/header.html', '<header>Updated {{site.name}}</header>');
  changed = await build(site, out, { incremental: true });
  assert.deepEqual(changed.rendered, ['pages/guide/index.md', 'pages/index.md']);
  await put(site, 'assets/style.css', 'body { color: navy; }');
  changed = await build(site, out, { incremental: true });
  assert.deepEqual(changed.rendered, []);
  assert.deepEqual(changed.copied, ['assets/style.css']);
  await fs.rm(path.join(site, 'pages/lone.md'));
  await fs.rm(path.join(site, 'assets/style.css'));
  changed = await build(site, out, { incremental: true });
  assert.deepEqual(changed.removed, ['assets/style.css', 'lone.html']);
  assert.equal(await text(out, 'manual.txt'), 'keep');
  const before = await text(out, 'index.html');
  await build(site, out);
  assert.equal(await text(out, 'index.html'), before);
  assert.equal(await text(out, 'manual.txt'), 'keep');
});


test('invalid edits do not publish partial updates; later correction recovers', async t => {
  const { site, out } = await fixture(t);
  await build(site, out);
  const oldHome = await text(out, 'index.html');
  const oldManifest = await text(out, '.atlas-manifest.json');
  await put(site, 'pages/index.md', '# Changed\n\n[Broken](missing.md)');
  await put(site, 'pages/guide/index.md', '# Changed guide');
  await assert.rejects(build(site, out, { incremental: true }));
  assert.equal(await text(out, 'index.html'), oldHome);
  assert.equal(await text(out, '.atlas-manifest.json'), oldManifest);
  await put(site, 'pages/missing.md', '# New page');
  await build(site, out, { incremental: true });
  assert.match(await text(out, 'index.html'), /href\s*=\s*["']\/missing.html["']/);
  assert.match(await text(out, 'guide/index.html'), /Changed guide/);
});


test('nested partials, cycle checks and missing includes', async t => {
  const { site, out } = await fixture(t);
  await put(site, 'partials/header.html', '<header>{{> shared/name}}</header>');
  await put(site, 'partials/shared/name.html', '{{site.name}}');
  await build(site, out);
  await put(site, 'partials/shared/name.html', '{{> header}}');
  await assert.rejects(build(site, out, { incremental: true }));
  await put(site, 'partials/shared/name.html', 'Fixed');
  await put(site, 'pages/guide/index.md', '{{include absent.txt}}');
  await assert.rejects(build(site, out, { incremental: true }));
  await put(site, 'pages/guide/absent.txt', 'Now available');
  await build(site, out, { incremental: true });
  assert.match(await text(out, 'guide/index.html'), /Now available/);
});


test('CLI clean and incremental builds report work', async t => {
  const { site, out } = await fixture(t);
  const cli = path.join(repo, 'bin/atlas.js');
  let run = spawnSync(process.execPath, [cli, 'build', site, out], { encoding: 'utf8' });
  assert.equal(run.status, 0, run.stderr);
  assert.equal(JSON.parse(run.stdout).rendered.length, 2);
  run = spawnSync(process.execPath, [cli, 'build', site, out, '--incremental'], { encoding: 'utf8' });
  assert.equal(run.status, 0, run.stderr);
  assert.deepEqual(JSON.parse(run.stdout).rendered, []);
  run = spawnSync(process.execPath, [cli, 'build'], { encoding: 'utf8' });
  assert.notEqual(run.status, 0);
});


test('watch rebuilds after a source edit and can be closed', { timeout: 5000 }, async t => {
  const { site, out } = await fixture(t);
  let resolveUpdate, rejectUpdate;
  const updated = new Promise((resolve, reject) => { resolveUpdate = resolve; rejectUpdate = reject; });
  let seen = 0;
  const handle = await watch(site, out, { onBuild: () => { if (++seen > 1) resolveUpdate(); }, onError: rejectUpdate });
  try {
    const incoming = path.join(path.dirname(site), 'incoming-page.md');
    await fs.writeFile(incoming, '# Watched change');
    await fs.rename(incoming, path.join(site, 'pages/index.md'));
    await updated;
    assert.match(await text(out, 'index.html'), /Watched change/);
  } finally {
    await handle.close();
  }
});


test('nested include dependency is rebuilt and include cycles are rejected', async t => {
  const { site, out } = await fixture(t);
  await put(site, 'pages/snippets/install.md.txt', 'Before\n\n{{include detail.txt}}');
  await put(site, 'pages/snippets/detail.txt', 'Deep content');
  await build(site, out);
  assert.match(await text(out, 'guide/index.html'), /Deep content/);
  await put(site, 'pages/snippets/detail.txt', 'Revised deep content');
  const changed = await build(site, out, { incremental: true });
  assert.deepEqual(changed.rendered, ['pages/guide/index.md']);
  assert.match(await text(out, 'guide/index.html'), /Revised deep content/);
  const old = await text(out, 'guide/index.html');
  await put(site, 'pages/snippets/detail.txt', '{{include install.md.txt}}');
  await assert.rejects(build(site, out, { incremental: true }));
  assert.equal(await text(out, 'guide/index.html'), old);
});


test('missing cache or missing output triggers rebuild without deleting unrelated files', async t => {
  const { site, out } = await fixture(t);
  await build(site, out);
  await put(out, 'private.dat', 'leave me alone');
  await fs.rm(path.join(out, 'guide/index.html'));
  assert.deepEqual((await build(site, out, { incremental: true })).rendered, ['pages/guide/index.md']);
  await put(out, '.atlas-manifest.json', '{invalid');
  const result = await build(site, out, { incremental: true });
  assert.deepEqual(result.rendered, ['pages/guide/index.md', 'pages/index.md']);
  assert.equal(await text(out, 'private.dat'), 'leave me alone');
});


test('site name and route metadata changes invalidate dependent outputs', async t => {
  const { site, out } = await fixture(t);
  await build(site, out);
  await put(site, 'data/site.json', '{"name":"New & Co"}');
  let result = await build(site, out, { incremental: true });
  assert.deepEqual(result.rendered, ['pages/guide/index.md', 'pages/index.md']);
  assert.match(await text(out, 'index.html'), /New &amp; Co/);
  await put(site, 'pages/guide/index.md', '---\ntitle: Revised guide\norder: -2\n---\n# Guide');
  result = await build(site, out, { incremental: true });
  assert.deepEqual(result.rendered, ['pages/guide/index.md', 'pages/index.md']);
  assert.match(await text(out, 'index.html'), /Revised guide/);
});
