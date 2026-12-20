import path from 'node:path';
import { read } from './files.js';
import { escapeHtml } from './escape.js';

export async function renderTemplate(root, page, body, nav, siteName, deps) {
  const layout = path.posix.join('layouts', page.layout + '.html');
  deps.add(layout);
  let text = (await read(root, layout)).toString('utf8');
  const pattern = /\{\{>\s*([^}\s]+)\s*\}\}/g;
  for (const m of [...text.matchAll(pattern)]) {
    const partial = path.posix.join('partials', m[1] + '.html');
    deps.add(partial);
    text = text.replace(m[0], (await read(root, partial)).toString('utf8'));
  }
  const values = { title: escapeHtml(page.title), body, nav, 'site.name': escapeHtml(siteName) };
  return text.replace(/\{\{\s*([\w.]+)\s*\}\}/g, (_, key) => values[key] ?? '');
}
