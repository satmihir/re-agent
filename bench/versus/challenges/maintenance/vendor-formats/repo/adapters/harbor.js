// Harbor sends a slash-delimited catalog hierarchy, root first.
export function adapt(input) {
  const path = input.category.split('/').map(s => s.trim()).filter(Boolean);
  return { sku: input.sku, category: path[0] ?? '', path };
}
