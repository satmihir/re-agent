import { test } from 'node:test';
import assert from 'node:assert/strict';
import { LabelIndex } from '../src/catalog.js';

test('replacing and deleting ordinary labels preserves other documents', () => {
  const index = new LabelIndex();
  index.put('a', ['news', 'local']);
  index.put('b', ['news']);
  index.put('a', ['sports']);
  assert.deepEqual(index.find(['news']), ['b']);
  assert.deepEqual(index.find(['sports']), ['a']);
  index.remove('a');
  assert.deepEqual(index.find(['sports']), []);
  assert.deepEqual(index.find(['news']), ['b']);
});

test('a rejected replacement does not modify existing entries', () => {
  const index = new LabelIndex();
  index.put('a', ['news']);
  assert.throws(() => index.put('a', [null]), TypeError);
  assert.deepEqual(index.find(['news']), ['a']);
});
