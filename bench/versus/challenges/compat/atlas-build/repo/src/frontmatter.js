import path from 'node:path';

export function parsePage(text, source) {
  const lines = text.replaceAll('\r\n', '\n').split('\n');
  const meta = {};
  if (lines[0] === '---') {
    const end = lines.indexOf('---', 1);
    if (end < 0) throw new Error(`unclosed front matter: ${source}`);
    for (const line of lines.slice(1, end)) {
      const match = /^([a-z]+):\s*(.*)$/.exec(line);
      if (!match) throw new Error(`invalid front matter: ${source}`);
      meta[match[1]] = match[2];
    }
    lines.splice(0, end + 1);
  }
  if (meta.order !== undefined && !/^-?\d+$/.test(meta.order)) throw new Error(`invalid order: ${source}`);
  if (meta.draft !== undefined && !['true', 'false'].includes(meta.draft)) throw new Error(`invalid draft: ${source}`);
  return { source, title: meta.title ?? path.posix.basename(source, '.md'), layout: meta.layout ?? 'page', order: Number(meta.order ?? 0), draft: meta.draft === 'true', body: lines.join('\n') };
}
