// Convert a plain UTF-8 export into block-level document objects.
export function parseDocument(input) {
  const normalized = input.replace(/\r\n/g, '\n').replace(/^[ \t\n]+|[ \t\n]+$/g, '');
  if (!normalized) return [];
  return normalized.split(/\n[ \t]*\n/).map(block => {
    const heading = /^(#{1,2})[ \t]+([^\n]+)$/.exec(block);
    if (heading) return { type: 'heading', level: heading[1].length, text: heading[2] };
    return { type: 'paragraph', text: block.split('\n').join(' ') };
  });
}
