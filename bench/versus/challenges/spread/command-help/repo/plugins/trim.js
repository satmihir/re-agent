export function run(text, options = {}) {
  const side = options.side ?? 'both';
  if (!['both', 'start', 'end'].includes(side)) throw new Error('invalid side');
  return side === 'start' ? text.trimStart() : side === 'end' ? text.trimEnd() : text.trim();
}
