export function run(text, options = {}) {
  const count = options.count ?? 10;
  if (!Number.isInteger(count) || count < 0) throw new Error('invalid count');
  return text.split('\n').slice(0, count).join('\n');
}
