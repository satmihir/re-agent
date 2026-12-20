import { test } from 'node:test';
import assert from 'node:assert/strict';
import { loadCatalog } from '../src/catalog.js';

const catalog = loadCatalog();
test('resolve ordinary orders and preserve quoted names', () => {
  assert.deepEqual(catalog.resolve('Alder', 'AL-CUP-BLK-12'), { id: 'A-100', name: 'Mug, ink black, 12 oz', bin: 'A01-04' });
  assert.deepEqual(catalog.resolve('Beacon', 'BC-TRAY-OAK-S'), { id: 'B-100', name: 'Oak serving tray, small', bin: 'B01-06' });
  assert.equal(catalog.resolve('Alder', 'AL-CUP-RED-08').name, 'Mug "Poppy", red, 8 oz');
});
test('unknown suppliers and case variants are not folded', () => {
  assert.equal(catalog.resolve('alder', 'AL-CUP-BLK-12'), null);
  assert.equal(catalog.resolve('Alder', 'al-cup-blk-12'), null);
  assert.notDeepEqual(catalog.resolve('Beacon', 'BC-CNDL-SGE-02'), catalog.resolve('Beacon', 'BC-CNDL-sge-02'));
});
