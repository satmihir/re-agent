import { test } from 'node:test';
import { strict as assert } from 'node:assert';
import { spawnSync } from 'node:child_process';
import { resolveOptions } from '../src/options.js';

function cli(args, extra = {}) {
  return spawnSync(process.execPath, ['bin/page-label.js', ...args], {
    encoding: 'utf8', env: { ...process.env, PAGE_OFFSET: '', ...extra }
  });
}

test('zero is an explicit override at either precedence level', () => {
  assert.deepEqual(resolveOptions(['--offset', '0', '7'], { PAGE_OFFSET: '5' }), { page: 7, offset: 0 });
  assert.deepEqual(resolveOptions(['7'], { PAGE_OFFSET: '0' }), { page: 7, offset: 0 });
  assert.equal(cli(['--offset', '0', '7'], { PAGE_OFFSET: '5' }).stdout, 'Page 7\n');
  assert.equal(cli(['7'], { PAGE_OFFSET: '0' }).stdout, 'Page 7\n');
});

test('other precedence and error behavior remain intact', () => {
  assert.deepEqual(resolveOptions(['7'], {}), { page: 7, offset: 1 });
  assert.deepEqual(resolveOptions(['7'], { PAGE_OFFSET: '' }), { page: 7, offset: 1 });
  assert.deepEqual(resolveOptions(['--offset', '-2', '7'], { PAGE_OFFSET: '9' }), { page: 7, offset: -2 });
  assert.deepEqual(resolveOptions(['--offset', '3', '--offset', '4', '7'], {}), { page: 7, offset: 4 });
  assert.throws(() => resolveOptions(['7'], { PAGE_OFFSET: 'abc' }), /integer/);
  assert.notEqual(cli(['--offset']).status, 0);
  assert.notEqual(cli(['--wat', '7']).status, 0);
});
