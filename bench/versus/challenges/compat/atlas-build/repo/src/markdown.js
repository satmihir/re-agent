import { escapeHtml } from './escape.js';
import { linkTo } from './routes.js';

function inline(text, source, pages) {
  let output = '', last = 0;
  for (const m of text.matchAll(/\[([^\]]+)\]\(([^)]+)\)/g)) {
    output += escapeHtml(text.slice(last, m.index));
    output += `<a href="${escapeHtml(linkTo(source, m[2], pages))}">${escapeHtml(m[1])}</a>`;
    last = m.index + m[0].length;
  }
  return output + escapeHtml(text.slice(last));
}

export function markdown(text, source, pages) {
  const blocks = text.trim().split(/\n\s*\n/).filter(Boolean);
  return blocks.map(block => {
    const heading = /^(#{1,2})\s+([^\n]+)$/.exec(block);
    if (heading) return `<h${heading[1].length}>${inline(heading[2], source, pages)}</h${heading[1].length}>`;
    return `<p>${inline(block.replaceAll('\n', ' '), source, pages)}</p>`;
  }).join('\n');
}
