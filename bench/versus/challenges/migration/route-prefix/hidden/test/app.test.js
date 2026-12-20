import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { execFileSync } from 'node:child_process';
import { createRouter, loadConfig } from '../app.js';

const routes = [
  { name: 'home', path: '/' },
  { name: 'sku', path: '/items/:id' },
  { name: 'bin', path: '/bins/:zone/:code' },
  { name: 'list', path: '/list' }
];
const router = () => createRouter({ prefix: '//app//warehouse/', routes });

test('normalized mounts, root route, and segment boundaries', () => {
  const r = router();
  assert.equal(r.url('home'), '/app/warehouse/');
  assert.deepEqual(r.resolve('/app//warehouse///?q=1'), { name: 'home', params: {} });
  assert.deepEqual(r.resolve('/app/warehouse'), { name: 'home', params: {} });
  assert.equal(r.resolve('/app/warehouses/items/9'), null);
  assert.equal(r.resolve('/app/warehouseish'), null);
  assert.equal(r.resolve('app/warehouse/list'), null);
  assert.deepEqual(r.handle('/app/warehouse/list#section'), { status: 200, route: 'list', params: {} });
  assert.deepEqual(r.handle('/app/warehouse/lists'), { status: 404 });
  const root = createRouter({ routes });
  assert.equal(root.url('home'), '/');
  assert.equal(root.url('list'), '/list');
  assert.deepEqual(root.resolve('//list//'), { name: 'list', params: {} });
  assert.equal(root.manifest().prefix, '/');
});

test('path segments round-trip independently of slash, query and fragment characters', () => {
  const r = router();
  for (const id of ['a/b', 'a?b#c', '100% done', '雪 + &', 'x.y']) {
    const url = r.url('sku', { id }, { z: 'a/b', a: 'white space' });
    assert.equal(url, `/app/warehouse/items/${encodeURIComponent(id)}?a=white+space&z=a%2Fb`);
    assert.deepEqual(r.resolve(url + '#details'), { name: 'sku', params: { id } });
  }
  assert.deepEqual(r.resolve('/%61pp/warehouse/%69tems/a%2Fb'), { name: 'sku', params: { id: 'a/b' } });
  assert.deepEqual(r.resolve('/app/warehouse/bins/a%20b/x%2Fy'), { name: 'bin', params: { zone: 'a b', code: 'x/y' } });
  for (const target of ['/app/warehouse/items/%', '/app/warehouse/items/%XX', '/app/warehouse/items/%C3%28', '/app/warehouse/%XX/5']) assert.equal(r.resolve(target), null);
});

test('invalid templates, ambiguous routes, duplicate names and invalid prefixes fail at creation', () => {
  const route = (name, path) => ({ name, path });
  const invalid = [
    { prefix: 'app', routes }, { prefix: '/a/../b', routes }, { prefix: '/a?b', routes },
    { routes: [route('a', '/x/:id/:id')] }, { routes: [route('a', '/x/:bad-name')] },
    { routes: [route('a', '/x/..')] }, { routes: [route('a', '/x/%20')] },
    { routes: [route('a', '/x'), route('a', '/y')] },
    { routes: [route('a', '/x//:id/'), route('b', '/x/:other')] },
    { routes: [route('a', '/:thing/a'), route('b', '/x/:id')] },
    { routes: [route('a', '/items/fixed'), route('b', '/items/:id')] }
  ];
  for (const config of invalid) assert.throws(() => createRouter(config));
  assert.doesNotThrow(() => createRouter({ routes: [route('a', '/one/:id'), route('b', '/two/:id')] }));
});

test('reverse validates exact parameter and query objects', () => {
  const r = router();
  for (const call of [
    () => r.url('missing'), () => r.url('sku'), () => r.url('sku', { id: '' }),
    () => r.url('sku', { id: 7 }), () => r.url('sku', { id: 'ok', extra: 'x' }),
    () => r.url('list', { id: 'x' }), () => r.url('list', {}, { bad: 1 }),
    () => r.url('list', {}, { bad: null }), () => r.url('list', {}, ['x'])
  ]) assert.throws(call);
  const original = { prefix: '/w//', routes: [{ name: 'x', path: '//x///:id/' }] };
  const saved = structuredClone(original);
  const configured = createRouter(original);
  assert.deepEqual(original, saved);
  assert.equal(configured.url('x', { id: 'z' }), '/w/x/z');
  assert.deepEqual(configured.manifest(), { prefix: '/w', routes: [{ name: 'x', path: '/w/x/:id' }] });
});

test('consumers share reverse routing and preserve pagination query', () => {
  const r = router();
  const params = { zone: 'North / 1', code: 'A&B' };
  const path = '/app/warehouse/bins/North%20%2F%201/A%26B';
  assert.deepEqual(r.redirect('bin', params, { next: '/home page' }), { status: 302, location: path + '?next=%2Fhome+page' });
  assert.deepEqual(r.breadcrumbs([{ label: 'Bin & shelf', name: 'bin', params }]), [{ label: 'Bin & shelf', href: path }]);
  assert.deepEqual(r.pagination('bin', params, 2, 3, { q: 'blue box', page: 'old' }), {
    previous: path + '?page=1&q=blue+box', next: path + '?page=3&q=blue+box'
  });
  assert.deepEqual(r.pagination('list', {}, 1, 1), { previous: null, next: null });
  assert.throws(() => r.pagination('list', {}, 0, 2));
  assert.equal(r.asset('icons/雪 #1.svg'), '/app/warehouse/assets/icons/%E9%9B%AA%20%231.svg');
  for (const asset of ['', '/icons/x', 'icons/', 'icons//x', '../secrets', 'x/./a']) assert.throws(() => r.asset(asset));
  assert.deepEqual(r.manifest(), { prefix: '/app/warehouse', routes: [
    { name: 'home', path: '/app/warehouse/' }, { name: 'sku', path: '/app/warehouse/items/:id' },
    { name: 'bin', path: '/app/warehouse/bins/:zone/:code' }, { name: 'list', path: '/app/warehouse/list' }
  ] });
});

test('config loader and CLI produce the same results as the SDK', () => {
  const dir = mkdtempSync(join(tmpdir(), 'dockline-'));
  const filename = join(dir, 'site.json');
  const config = { prefix: '/v2//', routes };
  try {
    writeFileSync(filename, JSON.stringify(config));
    const r = createRouter(loadConfig(filename));
    const cli = (...args) => JSON.parse(execFileSync(process.execPath, ['cli.js', filename, ...args], { encoding: 'utf8' }));
    const params = { id: 'a/b & x' }, query = { q: 'two words' };
    assert.equal(cli('url', 'sku', JSON.stringify(params), JSON.stringify(query)), r.url('sku', params, query));
    assert.deepEqual(cli('resolve', r.url('sku', params, query)), r.resolve(r.url('sku', params, query)));
    assert.deepEqual(cli('redirect', 'sku', JSON.stringify(params), JSON.stringify(query)), r.redirect('sku', params, query));
    assert.deepEqual(cli('page', 'sku', JSON.stringify(params), '2', '3', JSON.stringify(query)), r.pagination('sku', params, 2, 3, query));
    assert.deepEqual(cli('manifest'), r.manifest());
    assert.equal(cli('asset', 'img/a b.svg'), r.asset('img/a b.svg'));
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
