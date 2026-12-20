// Elm sends tags separated by pipes; backslash quotes a literal pipe or backslash.
export function adapt(input) {
  const tags = input.tags ? input.tags.split('|') : [];
  return { sku: input.sku, tags };
}
