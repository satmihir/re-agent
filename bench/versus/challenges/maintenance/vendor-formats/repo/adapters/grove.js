// Grove publishes stock in multiple warehouses. Sum identical sku/site pairs.
export function adapt(rows) {
  const groups = new Map();
  for (const { sku, site, units } of rows) {
    const key = `${sku}:${site}`;
    const item = groups.get(key) || { sku, site, units: 0 };
    item.units += units;
    groups.set(key, item);
  }
  return [...groups.values()];
}
