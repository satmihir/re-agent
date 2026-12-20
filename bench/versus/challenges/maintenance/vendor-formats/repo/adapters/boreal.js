// Boreal timestamps carry an explicit offset. Reports are grouped by UTC day.
export function adapt(input) {
  const { sku, at, units } = input;
  const instant = new Date(at);
  if (Number.isNaN(instant.valueOf())) throw new Error('invalid timestamp');
  return { sku, day: at.slice(0, 10), units };
}
