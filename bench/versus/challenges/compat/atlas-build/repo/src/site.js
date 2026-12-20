import { walk, read } from './files.js';
import { parsePage } from './frontmatter.js';

export async function loadSite(root) {
  const pages = new Map();
  for (const relative of await walk(root, 'pages')) {
    if (!relative.endsWith('.md')) continue;
    const page = parsePage((await read(root, relative)).toString('utf8'), relative);
    if (!page.draft) pages.set(relative, page);
  }
  let site = {};
  try { site = JSON.parse((await read(root, 'data/site.json')).toString('utf8')); }
  catch (e) { if (e.code !== 'ENOENT') throw e; }
  return { pages, name: site.name ?? 'Docs', assets: await walk(root, 'assets') };
}
