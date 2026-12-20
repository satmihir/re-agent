function interpolate(template, vars) {
  return template.replace(/\{\{|\}\}|\{([A-Za-z][A-Za-z0-9_]*)\}/g, (part, name) => {
    if (part === '{{') return '{';
    if (part === '}}') return '}';
    return Object.hasOwn(vars, name) ? String(vars[name]) : part;
  });
}

export function render(bundles, locale, domain, key, vars = {}) {
  const seen = new Set();
  while (locale && !seen.has(locale)) {
    seen.add(locale);
    const bundle = bundles.find(b => b.locale === locale && b.domain === domain);
    if (!bundle) return null;
    const message = bundle.messages[key];
    if (message) {
      let template;
      if (message.type === 'text') template = message.template;
      else if (message.type === 'plural') template = message.choices[vars[message.variable] === 1 ? 'one' : 'other'];
      else if (message.type === 'select') template = message.choices[String(vars[message.variable])] ?? message.choices.other;
      else throw new Error('Invalid message descriptor');
      return interpolate(template, vars);
    }
    locale = bundle.fallback;
  }
  return null;
}
