// Orchard invoices quote a price in cents and a percentage discount in basis points.
export function adapt(input) {
  const { sku, cents, discountBps = 0 } = input;
  const priceCents = Math.round(cents * (1 - Math.trunc(discountBps / 100) / 100));
  return { sku, priceCents, currency: 'USD' };
}
