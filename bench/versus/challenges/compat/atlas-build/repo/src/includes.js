import path from 'node:path';
import { read } from './files.js';

// v1 include files were standalone snippets; expansion is one level deep.
export async function expandIncludes(root, source, text, deps) {
  const regex = /\{\{include\s+([^}\s]+)\}\}/g;
  let result = '', last = 0;
  for (const match of text.matchAll(regex)) {
    result += text.slice(last, match.index);
    const relative = path.posix.join(path.posix.dirname(source), match[1]);
    result += (await read(root, relative)).toString('utf8');
    deps.add(relative);
    last = match.index + match[0].length;
  }
  return result + text.slice(last);
}
