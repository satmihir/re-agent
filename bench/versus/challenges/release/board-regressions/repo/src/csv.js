// RFC-style CSV for a spreadsheet round trip. Newlines are accepted inside a
// quoted cell, double quotes are doubled, and CRLF is accepted on input.
// The shape is intentionally flat: arrays use a pipe between values.
const COLUMNS = ['id','title','owner','status','priority','labels','depends','due','private'];

export function parseCsv(source) {
  if (typeof source !== 'string') throw new Error('CSV must be text');
  const rows = [];
  let row = [];
  let value = '';
  let quoted = false;
  let afterQuote = false;
  let atStart = true;
  for (let i = 0; i < source.length; i++) {
    const char = source[i];
    if (quoted) {
      if (char === '"') {
        if (source[i + 1] === '"') { value += '"'; i++; }
        else { quoted = false; afterQuote = true; }
      } else {
        value += char;
      }
      continue;
    }
    if (afterQuote && char !== ',' && char !== '\r' && char !== '\n') {
      throw new Error('characters after closing quote');
    }
    if (char === '"') {
      if (!atStart) throw new Error('unexpected quote');
      quoted = true;
      atStart = false;
    } else if (char === ',') {
      row.push(value);
      value = '';
      afterQuote = false;
      atStart = true;
    } else if (char === '\r' || char === '\n') {
      if (char === '\r' && source[i + 1] === '\n') i++;
      row.push(value);
      rows.push(row);
      row = [];
      value = '';
      afterQuote = false;
      atStart = true;
    } else {
      value += char;
      atStart = false;
    }
  }
  if (quoted) throw new Error('unclosed quote');
  if (row.length || value || afterQuote) {
    row.push(value);
    rows.push(row);
  }
  return rows;
}

function encode(value) {
  const text = String(value);
  return /[",\r\n]/.test(text) ? '"' + text.replaceAll('"','""') + '"' : text;
}

export function rowsToCsv(tasks) {
  const lines = [COLUMNS.join(',')];
  for (const task of tasks) {
    const row = COLUMNS.map(key => {
      const value = task[key];
      if (Array.isArray(value)) {
        if (value.some(part => part.includes('|'))) throw new Error('pipe cannot be exported in a list');
        return value.join('|');
      }
      return value ?? '';
    });
    lines.push(row.map(encode).join(','));
  }
  return lines.join('\n') + '\n';
}

export function rowsFromCsv(source) {
  const rows = parseCsv(source);
  if (!rows.length) throw new Error('missing CSV header');
  const header = rows.shift();
  if (header.length !== COLUMNS.length || COLUMNS.some((name, i) => header[i] !== name)) {
    throw new Error('invalid CSV header');
  }
  return rows.map((row, index) => {
    if (row.length !== COLUMNS.length) throw new Error(`invalid CSV row ${index + 2}`);
    const data = Object.fromEntries(COLUMNS.map((key, i) => [key, row[i]]));
    if (!/^\d+$/.test(data.priority)) throw new Error('invalid CSV priority');
    if (!['true','false'].includes(data.private)) throw new Error('invalid CSV private');
    return {...data, priority: Number(data.priority),
      labels: data.labels ? data.labels.split('|') : [],
      depends: data.depends ? data.depends.split('|') : [],
      due: data.due || null, private: data.private === 'true'};
  });
}
