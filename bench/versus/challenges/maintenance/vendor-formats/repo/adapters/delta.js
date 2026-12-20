// Delta line items either contain their own sku or refer to an included product.
export function adapt(input) {
  const products = new Map(input.products.map(p => [p.id, p.sku]));
  return input.lines.map(line => {
    const sku = line.sku || products.get(line.id);
    if (!sku) throw new Error('missing product');
    return { sku, quantity: line.quantity };
  });
}
