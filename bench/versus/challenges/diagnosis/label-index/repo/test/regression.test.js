import { test } from 'node:test';
import assert from 'node:assert/strict';
import { LabelIndex } from '../src/catalog.js';

test('editing an article removes its old label from search', () => {
  const index = new LabelIndex();
  index.put('article-1', [' News ', 'local']);
  index.put('article-2', ['news']);
  index.put('article-1', ['local']);
  assert.deepEqual(index.find(['NEWS']), ['article-2']);
  assert.deepEqual(index.find(['local']), ['article-1']);
});
