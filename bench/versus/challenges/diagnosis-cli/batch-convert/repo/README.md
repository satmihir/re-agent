# Batch Convert

A small text export filter used by a document-processing pipeline. Supply a UTF-8 document on standard input; `node bin/convert.js --format json|html|text` writes the converted document to stdout. The default format is text. Each nonempty block separated by blank lines is a paragraph, except a single line starting with `# ` or `## ` is a heading. Lines within a paragraph join with a space. JSON emits an array of objects with `type`, `text`, and, for headings, `level`. HTML escapes content. Text renders headings with matching `#` prefixes and a blank line between blocks. Newlines in input can be LF or CRLF. An empty document yields an empty array in JSON and no blocks in other formats.

Run `node --test` for library and CLI integration tests. No network or dependencies are required.
