import { test } from 'node:test';
import assert from 'node:assert/strict';
import { LabelIndex } from '../src/catalog.js';

test('normalized labels are removed on updates and deletions without harming other IDs', () => {
  const index = new LabelIndex();
  index.put('a', [' CAFE\u0301 ', 'BLUE', 'blue']);
  index.put('b', ['café', 'blue']);
  index.put('a', ['  GREEN  ', 'Blue']);
  assert.deepEqual(index.find(['CAFÉ']), ['b']);
  assert.deepEqual(index.find(['blue']), ['a', 'b']);
  assert.deepEqual(index.find(['blue', 'green'], 'all'), ['a']);
  index.remove('a');
  assert.deepEqual(index.find(['green', 'blue'], 'any'), ['b']);
  index.remove('missing');
  index.remove('b');
  assert.deepEqual(index.find(['café', 'blue']), []);
});

test('repeated replacements and mutable caller arrays do not leave ghosts', () => {
  const index = new LabelIndex();
  const labels = [' NEWS ', 'local'];
  index.put('z', labels);
  labels[0] = 'sports';
  index.put('z', ['  NEWS', 'News']);
  assert.deepEqual(index.find(['local']), []);
  index.put('z', []);
  assert.deepEqual(index.find(['news', 'sports']), []);
  index.put('z', ['LOCAL']);
  assert.deepEqual(index.find(['local']), ['z']);
  index.remove('z');
  assert.deepEqual(index.find(['local']), []);
});
