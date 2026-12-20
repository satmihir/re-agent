export function run(text, options = {}) {
  const spaces = options.spaces ?? 2;
  if (!Number.isInteger(spaces) || spaces < 0) throw new Error('invalid spaces');
  return text.split('\n').map(line => ' '.repeat(spaces) + line).join('\n');
}
