import { test } from 'node:test';
import assert from 'node:assert/strict';
import { convert } from '../index.js';

const run = (name, value) => convert(name, value);
test('Orchard keeps fractional percentage precision and rounds half up', () => {
  assert.equal(run('orchard', {sku:'A', cents:1000, discountBps:125}).priceCents, 988);
  assert.equal(run('orchard', {sku:'A', cents:1995, discountBps:1250}).priceCents, 1746);
  assert.equal(run('orchard', {sku:'A', cents:1, discountBps:5000}).priceCents, 1);
  assert.equal(run('orchard', {sku:'A', cents:210}).priceCents, 210);
});
test('Boreal groups by UTC not local date', () => {
  assert.equal(run('boreal', {sku:'B', at:'2026-01-01T00:30:00+02:00', units:1}).day, '2025-12-31');
  assert.equal(run('boreal', {sku:'B', at:'2026-12-31T23:30:00-04:00', units:1}).day, '2027-01-01');
  assert.throws(() => run('boreal', {sku:'B', at:'bad', units:1}));
});
test('Cedar handles quoted UTF-8, escaped quotes, commas, and newlines', () => {
  assert.deepEqual(run('cedar', 'C1,"Café, ""Large""",7'), {sku:'C1', title:'Café, "Large"', stock:7});
  assert.deepEqual(run('cedar', '"S,2","line\nbreak",0'), {sku:'S,2', title:'line\nbreak', stock:0});
});
test('Delta resolves references while preferring explicit SKU', () => {
  assert.deepEqual(run('delta', {products:[{id:'p1',sku:'D1'}], lines:[{productId:'p1',quantity:2},{sku:'OVERRIDE',productId:'p1',quantity:0}]}), [{sku:'D1',quantity:2},{sku:'OVERRIDE',quantity:0}]);
  assert.throws(() => run('delta', {products:[], lines:[{productId:'none',quantity:1}]}));
});
test('Elm decodes escaped pipe and backslash and retains empty tags', () => {
  assert.deepEqual(run('elm', {sku:'E', tags:'red\\|blue|green||path\\\\dir'}).tags, ['red|blue','green','','path\\dir']);
  assert.deepEqual(run('elm', {sku:'E', tags:''}).tags, []);
});
test('Fjord uses currency-specific minor units', () => {
  for (const [currency, expected] of [['USD',12.5],['JPY',1250],['KWD',1.25],['EUR',12.5]])
    assert.equal(run('fjord', {sku:'F', amount:1250, currency}).amountMajor, expected);
});
test('Grove separates colon-bearing keys and aggregates exact pairs in first-seen order', () => {
  const input = [{sku:'a:b',site:'c',units:2},{sku:'a',site:'b:c',units:5},{sku:'a:b',site:'c',units:-1}];
  assert.deepEqual(run('grove', input), [{sku:'a:b',site:'c',units:1},{sku:'a',site:'b:c',units:5}]);
});
test('Harbor retains hierarchy and picks deepest nonempty category', () => {
  assert.deepEqual(run('harbor', {sku:'H',category:' Home / Kitchen / Cups / '}), {sku:'H',category:'Cups',path:['Home','Kitchen','Cups']});
  assert.deepEqual(run('harbor', {sku:'H',category:' / '}), {sku:'H',category:'',path:[]});
});
test('Iris handles credits and ordinary grouped amounts', () => {
  assert.equal(run('iris', {invoice:'I',amount:'(1,234.50)'}).cents, -123450);
  assert.equal(run('iris', {invoice:'I',amount:'1,234.50'}).cents, 123450);
  assert.equal(run('iris', {invoice:'I',amount:'(0.05)'}).cents, -5);
});
test('Juniper sums duplicate SKUs without reordering first occurrence', () => {
  assert.deepEqual(run('juniper', [{sku:'J',units:3},{sku:'K',units:4},{sku:'J',units:-1}]), [{sku:'J',units:2},{sku:'K',units:4}]);
});
