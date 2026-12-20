import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createRunner, plugins } from '../runner.js';

const specs = {
  blank: ['whitespace', 'boolean', true],
  case: ['mode', 'string', 'upper', ['upper', 'lower']],
  count: ['unit', 'string', 'words', ['words', 'lines', 'chars']],
  encode: ['format', 'string', 'base64', ['base64', 'hex']],
  head: ['count', 'integer', 10, null, 0],
  indent: ['spaces', 'integer', 2, null, 0],
  number: ['start', 'integer', 1],
  prefix: ['marker', 'string', '> '],
  quote: ['style', 'string', 'double', ['single', 'double']],
  replace: ['replacement', 'string', '-'],
  reverse: ['unit', 'string', 'chars', ['chars', 'words', 'lines']],
  slug: ['separator', 'string', 'dash', ['dash', 'underscore']],
  sort: ['order', 'string', 'asc', ['asc', 'desc']],
  suffix: ['marker', 'string', ';'],
  tail: ['count', 'integer', 10, null, 0],
  trim: ['side', 'string', 'both', ['both', 'start', 'end']],
  unique: ['mode', 'string', 'exact', ['exact', 'fold']],
  wrap: ['width', 'integer', 40, null, 1],
};
const runner = createRunner();
const names = Object.keys(specs).sort();

for (const [name, [option, type, defaultValue, choices, min]] of Object.entries(specs)) {
  test(`${name}: direct plugin and dispatcher expose accurate option metadata`, () => {
    const help = plugins[name].help;
    assert.equal(help.name, name);
    assert.equal(typeof help.summary, 'string');
    assert.ok(help.summary.trim());
    assert.ok(Array.isArray(help.options));
    assert.equal(help.options.length, 1);
    const info = help.options[0];
    assert.equal(info.name, option);
    assert.equal(info.type, type);
    assert.deepEqual(info.default, defaultValue);
    if (choices) assert.deepEqual(new Set(info.choices), new Set(choices));
    if (min !== undefined) assert.equal(info.min, min);
    assert.deepEqual(runner.describe(name), help);
    assert.equal(runner.run(name, 'B a\n b', {}), runner.run(name, 'B a\n b', { [option]: defaultValue }));
    if (choices) {
      for (const value of choices) assert.doesNotThrow(() => runner.run(name, 'B a\n b', { [option]: value }));
      assert.throws(() => runner.run(name, 'B a', { [option]: 'not-an-option' }));
    }
  });
}

test('listing is sorted and help does not invoke custom commands', () => {
  assert.deepEqual(runner.listHelp().map(item => item.name), names);
  let calls = 0;
  const a = { name: 'a', summary: 'First', options: [] };
  const z = { name: 'z', summary: 'Last', options: [] };
  const custom = createRunner({ z: { help: z, run() { calls++; throw Error('executed'); } },
    a: { help: a, run() { calls++; throw Error('executed'); } } });
  assert.deepEqual(custom.listHelp(), [a, z]);
  assert.deepEqual(custom.describe('z'), z);
  assert.equal(calls, 0);
  let runError;
  try { custom.run('missing', ''); } catch (error) { runError = error; }
  assert.ok(runError instanceof Error);
  assert.throws(() => custom.describe('missing'), { name: runError.name, message: runError.message });
});

test('CLI exposes JSON lists and command help and rejects unknown names', () => {
  function cli(...args) { return spawnSync(process.execPath, ['cli.js', ...args], { encoding: 'utf8' }); }
  const all = cli('--help-json');
  assert.equal(all.status, 0, all.stderr);
  assert.deepEqual(JSON.parse(all.stdout), runner.listHelp());
  for (const name of names) {
    const one = cli('--help-json', name);
    assert.equal(one.status, 0, one.stderr);
    assert.deepEqual(JSON.parse(one.stdout), runner.describe(name));
  }
  const missing = cli('--help-json', 'missing');
  assert.notEqual(missing.status, 0);
  assert.ok(missing.stderr.trim(), 'expected a diagnostic on stderr');
  const original = cli('case', 'HeLLo', '{"mode":"lower"}');
  assert.equal(original.status, 0, original.stderr);
  assert.equal(original.stdout, 'hello\n');
});
