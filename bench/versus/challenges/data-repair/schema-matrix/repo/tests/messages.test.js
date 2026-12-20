import {test} from 'node:test';
import assert from 'node:assert/strict';
import {loadResources, pack, unpack} from '../src/pack.js';
import {render} from '../src/render.js';

test('new-format message survives transport and interpolation', () => {
  const archive = unpack(pack(loadResources()));
  assert.equal(render(archive, 'en-US', 'orders', 'cancelled', {id:'X9'}), 'Order X9 was cancelled.');
});

test('unknown bundle and message are not guessed', () => {
  const archive = unpack(pack());
  assert.equal(render(archive, 'fr-FR', 'orders', 'cancelled'), null);
  assert.equal(render(archive, 'en-US', 'orders', 'no.such.key'), null);
});
