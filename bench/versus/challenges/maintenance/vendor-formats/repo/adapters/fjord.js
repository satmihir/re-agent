// Fjord amounts are integers in currency minor units.
export function adapt(input) {
  const { sku, amount, currency } = input;
  return { sku, amountMajor: amount / 100, currency };
}
