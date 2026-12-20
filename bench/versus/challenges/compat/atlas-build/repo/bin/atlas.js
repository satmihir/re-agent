#!/usr/bin/env node
import { build } from '../src/build.js';
import { watch } from '../src/watch.js';

const [command, site, output, ...options] = process.argv.slice(2);
if (!['build', 'watch'].includes(command) || !site || !output || options.some(x => x !== '--incremental') || (command === 'watch' && options.length)) {
  console.error('usage: atlas build <site> <output> [--incremental] | atlas watch <site> <output>');
  process.exitCode = 2;
} else if (command === 'watch') {
  await watch(site, output, { onBuild: result => console.log(JSON.stringify(result)), onError: error => console.error(error.message) });
} else {
  try { console.log(JSON.stringify(await build(site, output, { incremental: options.includes('--incremental') }))); }
  catch (error) { console.error(error.message); process.exitCode = 1; }
}
