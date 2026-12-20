import { readFileSync } from 'node:fs';
import { convert } from './index.js';

try {
  const [vendor, path] = process.argv.slice(2);
  if (!vendor || !path) throw new Error('usage: node cli.js VENDOR INPUT.json');
  const input = JSON.parse(readFileSync(path, 'utf8'));
  console.log(JSON.stringify(convert(vendor, input)));
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
