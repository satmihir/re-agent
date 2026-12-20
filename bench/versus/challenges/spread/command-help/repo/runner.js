import * as blank from './plugins/blank.js';
import * as changeCase from './plugins/case.js';
import * as count from './plugins/count.js';
import * as encode from './plugins/encode.js';
import * as head from './plugins/head.js';
import * as indent from './plugins/indent.js';
import * as number from './plugins/number.js';
import * as prefix from './plugins/prefix.js';
import * as quote from './plugins/quote.js';
import * as replace from './plugins/replace.js';
import * as reverse from './plugins/reverse.js';
import * as slug from './plugins/slug.js';
import * as sort from './plugins/sort.js';
import * as suffix from './plugins/suffix.js';
import * as tail from './plugins/tail.js';
import * as trim from './plugins/trim.js';
import * as unique from './plugins/unique.js';
import * as wrap from './plugins/wrap.js';

export const plugins = { blank, case: changeCase, count, encode, head, indent, number,
  prefix, quote, replace, reverse, slug, sort, suffix, tail, trim, unique, wrap };

export function createRunner(registry = plugins) {
  function get(name) {
    if (!Object.hasOwn(registry, name)) throw new Error(`unknown command: ${name}`);
    return registry[name];
  }
  return {
    run(name, text, options = {}) { return get(name).run(text, options); },
  };
}
