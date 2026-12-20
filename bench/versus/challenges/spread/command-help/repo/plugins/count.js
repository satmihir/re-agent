export function run(text, options = {}) {
  const unit = options.unit ?? 'words';
  if (!['words', 'lines', 'chars'].includes(unit)) throw new Error('invalid unit');
  if (unit === 'chars') return String([...text].length);
  if (unit === 'lines') return String(text ? text.split('\n').length : 0);
  return String(text.trim() ? text.trim().split(/\s+/u).length : 0);
}
