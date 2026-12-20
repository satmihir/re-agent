export function run(text, options = {}) {
  const separator = options.separator ?? 'dash';
  if (!['dash', 'underscore'].includes(separator)) throw new Error('invalid separator');
  const sep = separator === 'dash' ? '-' : '_';
  return text.toLowerCase().trim().split(/[^a-z0-9]+/u).filter(Boolean).join(sep);
}
