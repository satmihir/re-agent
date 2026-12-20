import { resolveOptions } from '../src/options.js';
import { pageLabel } from '../src/label.js';

try {
  const { page, offset } = resolveOptions(process.argv.slice(2));
  console.log(pageLabel(page, offset));
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
