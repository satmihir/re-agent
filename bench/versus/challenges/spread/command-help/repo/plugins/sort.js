export function run(text, options = {}) {
  const order = options.order ?? 'asc';
  if (!['asc', 'desc'].includes(order)) throw new Error('invalid order');
  const lines = text.split('\n').sort();
  return (order === 'desc' ? lines.reverse() : lines).join('\n');
}
