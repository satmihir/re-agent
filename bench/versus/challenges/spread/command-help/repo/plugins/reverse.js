export function run(text, options = {}) {
  const unit = options.unit ?? 'chars';
  if (!['chars', 'words', 'lines'].includes(unit)) throw new Error('invalid unit');
  if (unit === 'chars') return [...text].reverse().join('');
  const sep = unit === 'lines' ? '\n' : ' ';
  return text.split(sep).reverse().join(sep);
}
