// Iris accounting exports use parentheses for negative amounts and commas for grouping.
export function adapt(input) {
  const amount = Number(input.amount.replaceAll(',', ''));
  if (!Number.isFinite(amount)) throw new Error('invalid amount');
  return { invoice: input.invoice, cents: Math.round(amount * 100) };
}
