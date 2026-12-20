import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { renderManifest } from '../manifest.js';

const records = [
  {id: 'A,1', destination: 'Dock "A", east', packages: 0},
  {id: 'B', destination: 'line 1\r\nline 2', packages: 12},
  {id: null, destination: '', extra: 'ignored'},
  {id: false, destination: 'normal', packages: 4},
];
const csv = 'id,destination,packages\n"A,1","Dock ""A"", east",0\nB,"line 1\r\nline 2",12\n,,\nfalse,normal,4\n';

test('CSV header, escaping, missing values, order and newline', () => {
  assert.equal(renderManifest(records, {format:'csv'}), csv);
  assert.equal(renderManifest([], {format:'csv'}), 'id,destination,packages\n');
  assert.equal(renderManifest([{id:'x\ny', destination:'a\rb', packages:1}], {format:'csv'}), 'id,destination,packages\n"x\ny","a\rb",1\n');
});

test('JSON compatibility and errors', () => {
  const json = JSON.stringify(records, null, 2) + '\n';
  assert.equal(renderManifest(records), json);
  assert.equal(renderManifest(records, {format:'json'}), json);
  assert.throws(() => renderManifest(records, {format:'xml'}));
  assert.throws(() => renderManifest({}, {format:'csv'}));
});

test('CLI formats and errors', () => {
  const dir = mkdtempSync(join(tmpdir(), 'dispatch-'));
  try {
    const file = join(dir, 'in.json');
    writeFileSync(file, JSON.stringify(records));
    const run = (...args) => spawnSync(process.execPath, ['cli.js', file, ...args], {encoding:'utf8'});
    for (const [args, expected] of [[[], JSON.stringify(records, null, 2) + '\n'], [['--format','json'], JSON.stringify(records, null, 2) + '\n'], [['--format','csv'], csv]]) {
      const result = run(...args);
      assert.equal(result.status, 0, result.stderr);
      assert.equal(result.stdout, expected);
    }
    for (const args of [['--format'], ['--format','xml']]) {
      const result = run(...args);
      assert.notEqual(result.status, 0);
      assert.equal(result.stdout, '');
      assert.ok(result.stderr.trim());
    }
  } finally { rmSync(dir, {recursive:true, force:true}); }
});
