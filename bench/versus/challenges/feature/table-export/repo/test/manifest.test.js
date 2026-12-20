import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { renderManifest } from '../manifest.js';

test('library renders indented JSON with final newline', () => {
  const records = [{id: 'S1', destination: 'North', packages: 3}];
  assert.equal(renderManifest(records), JSON.stringify(records, null, 2) + '\n');
  assert.throws(() => renderManifest({}), /array/);
});

test('CLI reads JSON and handles bad arguments', () => {
  const result = spawnSync(process.execPath, ['cli.js', 'test/shipments.json'], {encoding: 'utf8'});
  assert.equal(result.status, 0);
  assert.equal(result.stdout, '[\n  {\n    "id": "A1",\n    "destination": "East",\n    "packages": 2\n  }\n]\n');
  const bad = spawnSync(process.execPath, ['cli.js'], {encoding: 'utf8'});
  assert.notEqual(bad.status, 0);
  assert.equal(bad.stdout, '');
  assert.match(bad.stderr, /usage/i);
});
