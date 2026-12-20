import { test } from 'node:test';
import { strict as assert } from 'node:assert';
import { resolveOptions } from '../src/options.js';
import { pageLabel } from '../src/label.js';

test('default and environment offsets', () => {
  assert.equal(pageLabel(...Object.values(resolveOptions(['4'], {}))), 'Page 5');
  assert.deepEqual(resolveOptions(['4'], { PAGE_OFFSET: '3' }), { page: 4, offset: 3 });
});

test('flag overrides environment', () => {
  assert.deepEqual(resolveOptions(['--offset', '2', '4'], { PAGE_OFFSET: '3' }), { page: 4, offset: 2 });
});

test('rejects malformed input', () => {
  assert.throws(() => resolveOptions(['--offset', 'bad', '4'], {}), /integer/);
  assert.throws(() => resolveOptions([], {}), /page number/);
});
