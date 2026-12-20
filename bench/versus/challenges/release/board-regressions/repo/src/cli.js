import { readFileSync, writeFileSync } from 'node:fs';
import { Board, nextDate } from './index.js';

// CLI documents are JSON so batch jobs can pass the same payloads as the SDK.
// State is only written after the command has completed without an error.
try {
  const [, , command, requestPath] = process.argv;
  if (!command || !requestPath || process.argv.length !== 4) throw new Error('usage: node src/cli.js COMMAND REQUEST.json');
  const request = JSON.parse(readFileSync(requestPath, 'utf8'));
  const board = new Board();
  const actor = request.actor;
  if (request.snapshot) board.restore(request.snapshot, actor);
  let result;
  switch (command) {
    case 'list': result = board.list(actor, request.query, request.options); break;
    case 'get': result = board.get(request.id, actor); break;
    case 'add': result = board.add(request.task, actor, request.expected); break;
    case 'update': result = board.update(request.id, request.changes, actor, request.expected); break;
    case 'remove': board.remove(request.id, actor, request.expected); result = null; break;
    case 'import': result = board.import(request.rows, actor, request.expected); break;
    case 'export': result = board.export(actor); break;
    case 'undo': result = board.undo(actor, request.expected); break;
    case 'next': result = nextDate(request.day, request.interval, request.offsetMinutes); break;
    default: throw new Error('unknown command');
  }
  const response = {result};
  if (request.saveTo) {
    const state = board.save(actor);
    writeFileSync(request.saveTo, JSON.stringify(state, null, 2) + '\n');
    response.revision = state.revision;
  }
  process.stdout.write(JSON.stringify(response) + '\n');
} catch (error) {
  process.stderr.write(`error: ${error.message}\n`);
  process.exitCode = 1;
}
