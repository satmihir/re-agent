// Cedar emits one UTF-8 CSV row per product: sku,title,stock.
export function adapt(line) {
  const fields = line.split(',');
  if (fields.length !== 3) throw new Error('expected three fields');
  const [sku, title, stock] = fields;
  return { sku, title, stock: Number(stock) };
}
