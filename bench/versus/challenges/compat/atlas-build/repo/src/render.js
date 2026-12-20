import { expandIncludes } from './includes.js';
import { markdown } from './markdown.js';
import { renderTemplate } from './templates.js';

export async function renderPage(root, page, site, nav) {
  const deps = new Set([page.source]);
  const body = await expandIncludes(root, page.source, page.body, deps);
  const html = markdown(body, page.source, site.pages);
  const rendered = await renderTemplate(root, page, html, nav, site.name, deps);
  return { html: rendered, deps };
}
