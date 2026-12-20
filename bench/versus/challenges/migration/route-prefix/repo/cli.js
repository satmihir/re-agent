import { createRouter, loadConfig } from './app.js';

// All commands print one JSON value, for use in shell scripts.
const [configPath, command, ...args] = process.argv.slice(2);
if (!configPath || !command) throw new Error('usage: node cli.js CONFIG COMMAND [ARGS...]');
const router = createRouter(loadConfig(configPath));
const json = (s, fallback) => s === undefined ? fallback : JSON.parse(s);
let result;
switch (command) {
  case 'resolve': result = router.resolve(args[0]); break;
  case 'handle': result = router.handle(args[0]); break;
  case 'url': result = router.url(args[0], json(args[1], {}), json(args[2], {})); break;
  case 'asset': result = router.asset(args[0]); break;
  case 'redirect': result = router.redirect(args[0], json(args[1], {}), json(args[2], {})); break;
  case 'page': result = router.pagination(args[0], json(args[1], {}), Number(args[2]), Number(args[3]), json(args[4], {})); break;
  case 'breadcrumbs': result = router.breadcrumbs(json(args[0], [])); break;
  case 'manifest': result = router.manifest(); break;
  default: throw new Error('unknown command');
}
console.log(JSON.stringify(result));
