const DEFAULT_OFFSET = 1;

function parseOffset(value, source) {
  if (!/^-?\d+$/.test(value)) {
    throw new Error(`${source} must be an integer`);
  }
  const offset = Number(value);
  if (!Number.isSafeInteger(offset)) {
    throw new Error(`${source} must be a safe integer`);
  }
  return offset;
}

// CLI values win over environment values, then the application default.
export function resolveOptions(args, env = process.env) {
  let flagOffset;
  let page;
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--offset') {
      if (++i === args.length) throw new Error('--offset needs a value');
      flagOffset = parseOffset(args[i], '--offset');
    } else if (args[i].startsWith('-') && !/^-\d+$/.test(args[i])) {
      throw new Error(`unknown option: ${args[i]}`);
    } else {
      if (page !== undefined) throw new Error('expected one page number');
      page = parseOffset(args[i], 'page');
    }
  }
  if (page === undefined) throw new Error('expected one page number');
  const envOffset = env.PAGE_OFFSET === undefined || env.PAGE_OFFSET === ''
    ? undefined : parseOffset(env.PAGE_OFFSET, 'PAGE_OFFSET');
  return { page, offset: flagOffset || envOffset || DEFAULT_OFFSET };
}
