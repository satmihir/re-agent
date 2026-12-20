export function run(text, options = {}) {
  const whitespace = options.whitespace ?? true;
  if (typeof whitespace !== 'boolean') throw new Error('invalid whitespace');
  return text.split('\n').filter(line => whitespace ? line.trim() !== '' : line !== '').join('\n');
}
