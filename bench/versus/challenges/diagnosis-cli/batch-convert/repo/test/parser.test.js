import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parseDocument } from '../src/document.js';
import { render } from '../src/render.js';

test('line endings and paragraphs', () => {
  assert.deepEqual(parseDocument('# Title\r\n\r\nfirst\r\nsecond\r\n'), [
    { type: 'heading', level: 1, text: 'Title' }, { type: 'paragraph', text: 'first second' }
  ]);
});

test('render HTML escapes values', () => {
  assert.equal(render([{ type: 'paragraph', text: '<tag> & "quoted"' }], 'html'), '<p>&lt;tag&gt; &amp; &quot;quoted&quot;</p>\n');
});

test('empty inputs', () => {
  assert.deepEqual(parseDocument(' \n\n'), []);
  assert.equal(render([], 'json'), '[]\n');
  assert.equal(render([], 'text'), '');
});
