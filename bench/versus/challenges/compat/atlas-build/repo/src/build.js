import fs from 'node:fs/promises';
import path from 'node:path';
import { read } from './files.js';
import { loadSite } from './site.js';
import { outputFor } from './routes.js';
import { navigation } from './navigation.js';
import { renderPage } from './render.js';

// The original builder wrote every output on each invocation. The preview
// command calls this too, but incremental state is not yet wired up.
export async function build(siteDir, outputDir, { incremental = false } = {}) {
  const root = path.resolve(siteDir), output = path.resolve(outputDir);
  const site = await loadSite(root);
  const nav = navigation(site.pages);
  const rendered = [], copied = [];
  await fs.mkdir(output, { recursive: true });
  for (const page of site.pages.values()) {
    const result = await renderPage(root, page, site, nav);
    const destination = path.join(output, outputFor(page.source));
    await fs.mkdir(path.dirname(destination), { recursive: true });
    await fs.writeFile(destination, result.html);
    rendered.push(page.source);
  }
  for (const asset of site.assets) {
    const destination = path.join(output, asset);
    await fs.mkdir(path.dirname(destination), { recursive: true });
    await fs.writeFile(destination, await read(root, asset));
    copied.push(asset);
  }
  return { rendered: rendered.sort(), copied: copied.sort(), removed: [] };
}
