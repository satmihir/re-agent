import { createRunner } from './runner.js';

const [command, text, options = '{}'] = process.argv.slice(2);
try {
  if (text === undefined) throw new Error('usage: node cli.js COMMAND TEXT [OPTIONS_JSON]');
  const result = createRunner().run(command, text, JSON.parse(options));
  process.stdout.write(result + '\n');
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
