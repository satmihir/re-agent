# Harbor lifecycle mail

Harbor sends plain-text mail for account and order events. `render(kind, data)` returns a string. Each event handler is in `templates/`; callers use the registry in `mail.js`. Unknown events throw. Values passed to templates are supplied by the application.

```
import { render } from './mail.js';
render('welcome', { name: 'Lin', team: 'Harbor' });
```

Run `npm test` offline on Node 22.
