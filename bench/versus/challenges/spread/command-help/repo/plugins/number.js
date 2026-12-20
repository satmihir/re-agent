export function run(text, options = {}) {
  const start = options.start ?? 1;
  if (!Number.isInteger(start)) throw new Error('invalid start');
  return text.split('\n').map((line, i) => `${i + start}: ${line}`).join('\n');
}
