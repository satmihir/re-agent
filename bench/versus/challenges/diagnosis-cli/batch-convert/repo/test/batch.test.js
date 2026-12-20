import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const cli = fileURLToPath(new URL('../bin/convert.js', import.meta.url));
const titles = ['Notes', 'Café', 'Plan & scope', 'A < B', 'Two words', 'Roadmap', 'Q4 review', '“Quoted”', '日本語', 'A-B'];
const bodies = ['First line', 'Two\nlines', 'x & y', '<draft>', 'A "quote"'];
const escape = value => value.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');

for (const [index, title] of titles.entries()) {
  for (const [variant, body] of bodies.entries()) {
    const level = (index + variant) % 2 + 1;
    const joined = body.replaceAll('\n', ' ');
    const newline = (index + variant) % 2 ? '\r\n' : '\n';
    const input = '#'.repeat(level) + ' ' + title + newline + newline + body.replaceAll('\n', newline) + newline;
    for (const format of ['json', 'html', 'text']) {
      test(`${format}: ${title}, paragraph variant ${variant + 1}`, () => {
        const output = spawnSync(process.execPath, [cli, '--format', format], { input, encoding: 'utf8' });
        assert.equal(output.status, 0, output.stderr);
        if (format === 'json') assert.deepEqual(JSON.parse(output.stdout), [
          { type: 'heading', level, text: title }, { type: 'paragraph', text: joined }
        ]);
        if (format === 'html') assert.equal(output.stdout, `<h${level}>${escape(title)}</h${level}>\n<p>${escape(joined)}</p>\n`);
        if (format === 'text') assert.equal(output.stdout, '#'.repeat(level) + ' ' + title + '\n\n' + joined + '\n');
      });
    }
  }
}

test('invalid format exits nonzero without document output', () => {
  const output = spawnSync(process.execPath, [cli, '--format', 'pdf'], { input: '# Example', encoding: 'utf8' });
  assert.notEqual(output.status, 0);
  assert.equal(output.stdout, '');
});
