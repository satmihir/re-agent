export function run(text, options = {}) {
  const width = options.width ?? 40;
  if (!Number.isInteger(width) || width < 1) throw new Error('invalid width');
  const out = []; let line = '';
  for (const word of text.split(/\s+/u).filter(Boolean)) {
    if (line && line.length + word.length + 1 > width) { out.push(line); line = ''; }
    line += (line ? ' ' : '') + word;
  }
  if (line) out.push(line);
  return out.join('\n');
}
