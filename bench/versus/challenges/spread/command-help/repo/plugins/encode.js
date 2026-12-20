export function run(text, options = {}) {
  const format = options.format ?? 'base64';
  if (!['base64', 'hex'].includes(format)) throw new Error('invalid format');
  return Buffer.from(text, 'utf8').toString(format);
}
