import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createRouter, loadConfig } from '../app.js';

const router = createRouter(loadConfig('fixtures/site.json'));
test('legacy warehouse routes link and resolve', () => {
  assert.equal(router.url('item', { id: 'A12' }), '/depot/items/A12');
  assert.deepEqual(router.resolve('/depot/items/A12?mode=detail'), { name: 'item', params: { id: 'A12' } });
  assert.deepEqual(router.handle('/depot/inventory'), { status: 200, route: 'inventory', params: {} });
  assert.deepEqual(router.handle('/depot/nope'), { status: 404 });
});
test('legacy report links and static assets', () => {
  assert.equal(router.asset('icons/box.svg'), '/depot/assets/icons/box.svg');
  assert.deepEqual(router.redirect('item', { id: 'A12' }), { status: 302, location: '/depot/items/A12' });
  assert.deepEqual(router.pagination('inventory', {}, 2, 3), { previous: '/depot/inventory?page=1', next: '/depot/inventory?page=3' });
  assert.deepEqual(router.breadcrumbs([{ label: 'Stock', name: 'inventory' }]), [{ label: 'Stock', href: '/depot/inventory' }]);
  assert.equal(router.manifest().routes[2].path, '/depot/items/:id');
});
test('CLI emits JSON', () => {
  const output = execFileSync(process.execPath, ['cli.js', 'fixtures/site.json', 'resolve', '/depot/items/A12'], { encoding: 'utf8' });
  assert.deepEqual(JSON.parse(output), { name: 'item', params: { id: 'A12' } });
});
