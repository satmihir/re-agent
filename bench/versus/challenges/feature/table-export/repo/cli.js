import { readFileSync } from 'node:fs';
import { renderManifest } from './manifest.js';

function main(args) {
  if (args.length !== 1) throw new Error('usage: node cli.js manifest.json');
  const records = JSON.parse(readFileSync(args[0], 'utf8'));
  process.stdout.write(renderManifest(records));
}

try {
  main(process.argv.slice(2));
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
