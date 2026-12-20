import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { parseDocument } from '../src/document.js';

const cli = fileURLToPath(new URL('../bin/convert.js', import.meta.url));

test('signature is removed only at document start', () => {
  assert.deepEqual(parseDocument('\uFEFF# Notes\n\nText\uFEFFinside'), [
    { type: 'heading', level: 1, text: 'Notes' }, { type: 'paragraph', text: 'Text\uFEFFinside' }
  ]);
  assert.deepEqual(parseDocument('\uFEFF'), []);
  assert.deepEqual(parseDocument('# A\n\n\uFEFF# B'), [
    { type: 'heading', level: 1, text: 'A' }, { type: 'paragraph', text: '\uFEFF# B' }
  ]);
});

test('UTF-8 signature is handled on stdin in all formats', () => {
  for (const format of ['text', 'html', 'json']) {
    const run = input => spawnSync(process.execPath, [cli, '--format', format], { input: Buffer.from(input), encoding: 'utf8' });
    const input = '# Résumé\r\n\r\nBody\n';
    const baseline = run(input), marked = run('\uFEFF' + input);
    assert.equal(marked.status, 0, marked.stderr);
    assert.equal(marked.stdout, baseline.stdout);
  }
});
