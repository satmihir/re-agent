import { escapeHtml } from './escape.js';
import { urlFor } from './routes.js';

export function navigation(pages) {
  const sorted = [...pages.values()].sort((a, b) => a.title.localeCompare(b.title));
  return '<ul>' + sorted.map(p => `<li><a href="${escapeHtml(urlFor(p.source))}">${escapeHtml(p.title)}</a></li>`).join('') + '</ul>';
}
