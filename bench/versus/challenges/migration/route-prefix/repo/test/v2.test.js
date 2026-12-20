import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createRouter } from '../app.js';

const config = { prefix: '//office//', routes: [
  { name: 'home', path: '/' }, { name: 'item', path: '/items/:id' },
  { name: 'search', path: '/search' }
] };
test('v2 mount normalizes boundaries and resolves encoded identifiers', () => {
  const router = createRouter(config);
  const url = router.url('item', { id: 'aisle/blue & gold' }, { q: 'a b' });
  assert.equal(url, '/office/items/aisle%2Fblue%20%26%20gold?q=a+b');
  assert.deepEqual(router.resolve(url), { name: 'item', params: { id: 'aisle/blue & gold' } });
  assert.equal(router.resolve('/offices/items/5'), null);
  assert.deepEqual(router.resolve('/office//items/5/'), { name: 'item', params: { id: '5' } });
});
test('v2 links across screens use the mounted encoded URL', () => {
  const router = createRouter(config);
  assert.equal(router.redirect('item', { id: 'a/b' }).location, '/office/items/a%2Fb');
  assert.deepEqual(router.breadcrumbs([{ label: 'Item', name: 'item', params: { id: 'a/b' } }]), [{ label: 'Item', href: '/office/items/a%2Fb' }]);
  assert.equal(router.asset('images/white box.svg'), '/office/assets/images/white%20box.svg');
  assert.equal(router.pagination('search', {}, 1, 2, { q: 'red box' }).next, '/office/search?page=2&q=red+box');
});
