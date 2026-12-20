// Juniper publishes one row per bin; the receiving system wants totals by sku.
export function adapt(rows) {
  const bySku = new Map();
  for (const row of rows) {
    bySku.set(row.sku, { sku: row.sku, units: row.units });
  }
  return [...bySku.values()];
}
