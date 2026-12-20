export function run(text, options = {}) {
  const style = options.style ?? 'double';
  if (!['single', 'double'].includes(style)) throw new Error('invalid style');
  const q = style === 'single' ? "'" : '"';
  return text.split('\n').map(line => q + line.replaceAll(q, '\\' + q) + q).join('\n');
}
