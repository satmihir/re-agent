import { parseDocument } from '../src/document.js';
import { render } from '../src/render.js';

function options(args) {
  if (args.length === 0) return 'text';
  if (args.length !== 2 || args[0] !== '--format' || !['json', 'html', 'text'].includes(args[1])) {
    throw new Error('usage: convert [--format json|html|text]');
  }
  return args[1];
}

try {
  const format = options(process.argv.slice(2));
  let text = '';
  process.stdin.setEncoding('utf8');
  for await (const chunk of process.stdin) text += chunk;
  process.stdout.write(render(parseDocument(text), format));
} catch (error) {
  console.error(error.message);
  process.exitCode = 2;
}
