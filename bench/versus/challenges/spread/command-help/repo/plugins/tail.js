export function run(text, options = {}) {
  const count = options.count ?? 10;
  if (!Number.isInteger(count) || count < 0) throw new Error('invalid count');
  return count === 0 ? '' : text.split('\n').slice(-count).join('\n');
}
