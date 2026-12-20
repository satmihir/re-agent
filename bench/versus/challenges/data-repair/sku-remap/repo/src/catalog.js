import { readFileSync } from 'node:fs';
import { parseCsv } from './csv.js';

const exportsBySupplier = {
  Alder: new URL('../data/alder.csv', import.meta.url),
  Beacon: new URL('../data/beacon.csv', import.meta.url),
};

export function loadCatalog() {
  const suppliers = new Map();
  for (const [supplier, path] of Object.entries(exportsBySupplier)) {
    const [header, ...rows] = parseCsv(readFileSync(path, 'utf8'));
    if (header.join(',') !== 'supplier_sku,catalog_id,display_name,stock_bin') throw new Error('Bad header');
    const items = new Map();
    for (const [sku, id, name, bin] of rows) {
      if (!sku || !id || !name || !bin || items.has(sku)) throw new Error(`Bad mapping: ${supplier}/${sku}`);
      items.set(sku, { id, name, bin });
    }
    suppliers.set(supplier, items);
  }
  return {
    resolve(supplier, sku) {
      const found = suppliers.get(supplier)?.get(sku);
      return found ? { ...found } : null;
    },
  };
}
