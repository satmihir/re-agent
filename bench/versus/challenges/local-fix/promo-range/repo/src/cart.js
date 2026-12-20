import { promotionDiscount } from './promotions.js';

// Prices and discounts are integer cents. Quantity is a nonnegative integer.
export function quoteCart(lines, promotion, at) {
  const subtotalCents = lines.reduce(
    (sum, line) => sum + line.unitCents * line.quantity, 0
  );
  const discountCents = promotionDiscount(subtotalCents, promotion, at);
  return { subtotalCents, discountCents, totalCents: subtotalCents - discountCents };
}
