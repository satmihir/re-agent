import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createRunner } from '../runner.js';

const runner = createRunner();
const examples = [
  ['blank', 'a\n \nb', { whitespace: false }, 'a\n \nb'],
  ['case', 'Hi', { mode: 'lower' }, 'hi'],
  ['count', 'one two', { unit: 'chars' }, '7'],
  ['encode', 'Hi', { format: 'hex' }, '4869'],
  ['head', 'a\nb\nc', { count: 2 }, 'a\nb'],
  ['indent', 'a\nb', { spaces: 1 }, ' a\n b'],
  ['number', 'a\nb', { start: 0 }, '0: a\n1: b'],
  ['prefix', 'a\nb', { marker: '*' }, '*a\n*b'],
  ['quote', 'a\nb', { style: 'single' }, "'a'\n'b'"],
  ['replace', 'a  b', { replacement: '_' }, 'a_b'],
  ['reverse', 'a b c', { unit: 'words' }, 'c b a'],
  ['slug', 'Hello World!', { separator: 'underscore' }, 'hello_world'],
  ['sort', 'c\na\nb', { order: 'desc' }, 'c\nb\na'],
  ['suffix', 'a\nb', { marker: '!' }, 'a!\nb!'],
  ['tail', 'a\nb\nc', { count: 1 }, 'c'],
  ['trim', ' a ', { side: 'start' }, 'a '],
  ['unique', 'A\na\nb', { mode: 'fold' }, 'A\nb'],
  ['wrap', 'one two three', { width: 7 }, 'one two\nthree'],
];
for (const [name, input, options, expected] of examples) {
  test(`${name} transforms input`, () => assert.equal(runner.run(name, input, options), expected));
}
test('unknown commands do not execute', () => assert.throws(() => runner.run('absent', 'x'), /unknown command/));
