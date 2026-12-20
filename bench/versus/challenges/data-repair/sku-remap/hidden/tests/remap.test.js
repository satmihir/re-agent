import { test } from 'node:test';
import assert from 'node:assert/strict';
import { loadCatalog } from '../src/catalog.js';

const c = loadCatalog();
const changes = [
  ['Alder', 'AL-CUP-BLK-12', 'AL-MUG-INK-12', {id:'A-100', name:'Mug, ink black, 12 oz', bin:'A01-04'}],
  ['Alder', 'AL-BOWL-CRM-06', 'AL-DISH-CRM-06', {id:'A-102', name:'Bowl, cream, 6 in', bin:'A02-03'}],
  ['Alder', 'AL-TEA-RED-04', 'AL-INF-RED-04', {id:'A-104', name:'Tea "Ruby", red, 4 oz', bin:'A03-02'}],
  ['Beacon', 'BC-TRAY-OAK-S', 'BC-SERVE-OAK-S', {id:'B-100', name:'Oak serving tray, small', bin:'B01-06'}],
  ['Beacon', 'BC-CNDL-SGE-02', 'BC-LIGHT-SGE-02', {id:'B-102', name:'Candle, sage, 2 pack', bin:'B02-08'}],
  ['Beacon', 'BC-TWL-NAV-L', 'BC-LINEN-NAV-L', {id:'B-104', name:'Towel "Harbor", navy, large', bin:'B03-05'}],
];
for (const [supplier, oldSku, newSku, expected] of changes) {
  test(`${supplier} ${oldSku} and ${newSku} resolve identically`, () => {
    assert.deepEqual(c.resolve(supplier, oldSku), expected);
    assert.deepEqual(c.resolve(supplier, newSku), expected);
    assert.equal(c.resolve(supplier, newSku.toLowerCase()), null);
  });
}
test('unrelated SKUs and supplier scoping stay intact', () => {
  assert.deepEqual(c.resolve('Beacon', 'BC-CNDL-sge-02'), {id:'B-103', name:'Candle, sea glass, 2 pack', bin:'B02-09'});
  assert.deepEqual(c.resolve('Alder', 'AL-CUP-RED-08'), {id:'A-101', name:'Mug "Poppy", red, 8 oz', bin:'A01-05'});
  assert.equal(c.resolve('Alder', 'BC-SERVE-OAK-S'), null);
  assert.equal(c.resolve('Beacon', 'AL-MUG-INK-12'), null);
  assert.equal(c.resolve('Beacon', 'unknown'), null);
});
