export function run(text, options = {}) {
  const mode = options.mode ?? 'exact';
  if (!['exact', 'fold'].includes(mode)) throw new Error('invalid mode');
  const seen = new Set();
  return text.split('\n').filter(line => {
    const key = mode === 'fold' ? line.toLowerCase() : line;
    if (seen.has(key)) return false;
    seen.add(key); return true;
  }).join('\n');
}
