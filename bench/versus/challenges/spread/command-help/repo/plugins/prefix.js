export function run(text, options = {}) {
  const marker = options.marker ?? '> ';
  if (typeof marker !== 'string') throw new Error('invalid marker');
  return text.split('\n').map(line => marker + line).join('\n');
}
