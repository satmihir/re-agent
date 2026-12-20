import { test } from 'node:test';
import assert from 'node:assert/strict';
import { convert } from '../index.js';

test('legacy flat feeds retain basic behavior', () => {
  assert.deepEqual(convert('orchard', {sku:'A', cents:1000, discountBps:1000}), {sku:'A', priceCents:900, currency:'USD'});
  assert.deepEqual(convert('boreal', {sku:'B', at:'2026-02-01T10:00:00Z', units:4}), {sku:'B', day:'2026-02-01', units:4});
  assert.deepEqual(convert('cedar', 'C,Pen,2'), {sku:'C', title:'Pen', stock:2});
  assert.deepEqual(convert('delta', {products:[], lines:[{sku:'D', quantity:3}]}), [{sku:'D', quantity:3}]);
  assert.deepEqual(convert('elm', {sku:'E', tags:'red|blue'}), {sku:'E', tags:['red','blue']});
  assert.deepEqual(convert('fjord', {sku:'F', amount:125, currency:'USD'}), {sku:'F', amountMajor:1.25, currency:'USD'});
  assert.deepEqual(convert('grove', [{sku:'G', site:'north', units:2}, {sku:'G', site:'north', units:1}]), [{sku:'G', site:'north', units:3}]);
  assert.deepEqual(convert('harbor', {sku:'H', category:'Home'}), {sku:'H', category:'Home', path:['Home']});
  assert.deepEqual(convert('iris', {invoice:'I', amount:'12.34'}), {invoice:'I', cents:1234});
  assert.deepEqual(convert('juniper', [{sku:'J', units:3}]), [{sku:'J', units:3}]);
});
