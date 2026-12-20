export function run(text, options = {}) {
  const replacement = options.replacement ?? '-';
  if (typeof replacement !== 'string') throw new Error('invalid replacement');
  return text.replace(/\s+/gu, () => replacement);
}
