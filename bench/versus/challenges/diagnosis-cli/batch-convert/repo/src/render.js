function escapeHtml(text) {
  return text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');
}

export function render(blocks, format) {
  if (format === 'json') return JSON.stringify(blocks) + '\n';
  if (format === 'html') return blocks.map(block => {
    const tag = block.type === 'heading' ? `h${block.level}` : 'p';
    return `<${tag}>${escapeHtml(block.text)}</${tag}>\n`;
  }).join('');
  if (format === 'text') return blocks.map(block => block.type === 'heading'
    ? '#'.repeat(block.level) + ' ' + block.text : block.text).join('\n\n') + (blocks.length ? '\n' : '');
  throw new Error(`unknown format: ${format}`);
}
