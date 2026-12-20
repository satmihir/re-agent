export function run(text, options = {}) {
  const mode = options.mode ?? 'upper';
  if (!['upper', 'lower'].includes(mode)) throw new Error('invalid mode');
  return mode === 'upper' ? text.toUpperCase() : text.toLowerCase();
}
