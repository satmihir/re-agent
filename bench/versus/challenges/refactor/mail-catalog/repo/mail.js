import { welcome } from './templates/welcome.js';
import { verify } from './templates/verify.js';
import { reset } from './templates/reset.js';
import { invite } from './templates/invite.js';
import { order } from './templates/order.js';
import { shipped } from './templates/shipped.js';
import { delivered } from './templates/delivered.js';
import { returned } from './templates/return.js';
import { refund } from './templates/refund.js';
import { invoice } from './templates/invoice.js';
import { payment } from './templates/payment.js';
import { renewal } from './templates/renewal.js';
import { cancel } from './templates/cancel.js';
import { closed } from './templates/closed.js';

const templates = { welcome, verify, reset, invite, order, shipped, delivered,
  return: returned, refund, invoice, payment, renewal, cancel, closed };

export function render(kind, data) {
  if (!Object.hasOwn(templates, kind)) throw new Error(`unknown event: ${kind}`);
  return templates[kind](data);
}
