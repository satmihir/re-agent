import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readdirSync, readFileSync} from 'node:fs';
// Independent consumer of the published v2 contract; candidate application code is not used.
function render(bundles, locale, domain, key, vars = {}) {
  const visited = new Set();
  while (locale && !visited.has(locale)) {
    visited.add(locale);
    const bundle = bundles.find(b => b.locale === locale && b.domain === domain);
    if (!bundle) return null;
    const entry = bundle.messages?.[key];
    if (entry) {
      let template;
      if (entry.type === 'text') template = entry.template;
      else if (entry.type === 'plural') template = entry.choices?.[vars[entry.variable] === 1 ? 'one' : 'other'];
      else if (entry.type === 'select') template = entry.choices?.[String(vars[entry.variable])] ?? entry.choices?.other;
      else throw new Error(`Invalid descriptor ${locale}/${domain}/${key}`);
      assert.equal(typeof template, 'string', `missing template ${locale}/${domain}/${key}`);
      return expected(template, vars);
    }
    locale = bundle.fallback;
  }
  return null;
}

// Approved source text, indexed independently of either packer or migrated resources.
const approved = [
['en-US','orders',null,{cancelled:'Order {id} was cancelled.',placed:'Order {id} was placed.',literal:'Use {{code}} at checkout.',items:['plural','count',{'one':'{count} item in your order','other':'{count} items in your order'}]}],
['en-GB','orders','en-US',{'delivery.notice':'Your parcel is on its way.','delivery.later':'Delivery after {time}.',collect:['select','mode',{pickup:'Collect from {location}',other:'Delivered to {location}'}]}],
['en-CA','orders','en-US',{placed:'We received order {id}.',returns:'Return by {date}.',boxes:['plural','count',{one:'{count} box ready',other:'{count} boxes ready'}]}],
['en-AU','orders','en-US',{arrival:'Expected on {date}, before {time}.',service:['select','mode',{express:'Express delivery',other:'Standard delivery'}],'tracking.label':'Tracking: {id}'}],
['en-US','billing',null,{paid:'Payment of {amount} received.',refund:'Refund sent to {card}.',invoices:['plural','count',{one:'{count} invoice due',other:'{count} invoices due'}]}],
['en-GB','billing','en-US',{'tax.label':'VAT included','tax.detail':'VAT: {amount}',paid:'Payment received: {amount}.'}],
['en-CA','billing','en-US',{tax:'GST/HST: {amount}',quote:'Your reference is "{reference}".',method:['select','kind',{card:'Paid by card',other:'Other payment'}]}],
['en-AU','billing','en-US',{'tax.label':'GST included','tax.detail':'GST: {amount}',refund:'Refund issued to {card}.'}],
['en-US','account',null,{welcome:'Welcome, {name}!',signedOut:'You are signed out.',sessions:['plural','count',{one:'{count} active session',other:'{count} active sessions'}]}],
['en-GB','account','en-US',{'security.reset':'Reset your password','security.changed':'Password changed on {date}.',welcome:'Welcome back, {name}.'}],
['en-CA','account','en-US',{status:['select','state',{locked:'Account locked',other:'Account active'}],greeting:'Hello {name}, welcome back.',signedOut:'You have signed out.'}],
['en-AU','account','en-US',{'profile.title':'Your profile','profile.edit':"Edit {name}'s profile",sessions:['plural','count',{one:'{count} device connected',other:'{count} devices connected'}]}],
['en-US','support',null,{ticket:'Case {id} is open.',wait:['plural','count',{one:'Wait {count} minute',other:'Wait {count} minutes'}],closed:'This case is closed.'}],
['en-GB','support','en-US',{ticket:'Enquiry {id} is open.',contact:'Contact us on {phone}.','hours.weekdays':'Monday to Friday','hours.weekend':'Closed at weekends'}],
['en-CA','support','en-US',{queue:['select','priority',{urgent:'Urgent queue',other:'Standard queue'}],ticket:'Request {id} is open.'}],
['en-AU','support','en-US',{'hours.weekdays':'Weekdays {start}–{end}','hours.weekend':'Weekend support unavailable',contact:'Call {phone} for help.'}],
['en-US','inventory',null,{available:'Available at {store}.',empty:'Out of stock.',quantity:['plural','count',{one:'{count} unit left',other:'{count} units left'}]}],
['en-GB','inventory','en-US',{available:'In stock at {store}.',empty:'Currently unavailable.',quantity:['plural','count',{one:'{count} item remaining',other:'{count} items remaining'}]}],
['en-CA','inventory','en-US',{'stock.store':'In store: {count}','stock.online':'Online: {count}',delivery:['select','method',{pickup:'Pickup available',other:'Shipping available'}]}],
['en-AU','inventory','en-US',{available:'Available from {store}.',delivery:['select','method',{pickup:'Collect in store',other:'Delivery available'}],'stock.notice':'Stock may change.'}],
];
const dir = new URL('../resources/', import.meta.url);
const vars = {id:'I1', name:'N', amount:'$9', card:'C', date:'D', time:'T', location:'L', reference:'R', count:7, mode:'x', kind:'x', state:'x', priority:'x', method:'x', phone:'P', start:'S', end:'E', store:'Shop'};
function expected(template, input) {
  return template.replace(/\{\{|\}\}|\{([A-Za-z][A-Za-z0-9_]*)\}/g, (x, key) => x === '{{' ? '{' : x === '}}' ? '}' : String(input[key] ?? x));
}

test('raw published JSON renders every approved message and fallback without a packaging adapter', () => {
  const bundles = readdirSync(dir).filter(x => x.endsWith('.json')).map(x => JSON.parse(readFileSync(new URL(x, dir), 'utf8')));
  for (const [locale, domain, fallback, messages] of approved) {
    const bundle = bundles.find(b => b.locale === locale && b.domain === domain);
    assert.ok(bundle, `${locale}/${domain}`);
    assert.equal(bundle.fallback ?? null, fallback, `${locale}/${domain} fallback`);
    for (const [key, value] of Object.entries(messages)) {
      const label = `${locale}/${domain}/${key}`;
      if (typeof value === 'string') assert.equal(render(bundles, locale, domain, key, vars), expected(value, vars), label);
      else {
        const [type, variable, choices] = value;
        for (const [choice, template] of Object.entries(choices)) {
          const input = {...vars, [variable]: type === 'plural' ? (choice === 'one' ? 1 : 2) : (choice === 'other' ? '__unknown__' : choice)};
          assert.equal(render(bundles, locale, domain, key, input), expected(template, input), `${label}/${choice}`);
        }
      }
    }
    if (fallback) {
      const base = approved.find(([l,d]) => l === fallback && d === domain);
      const missing = Object.keys(base[3]).find(key => !(key in messages) && typeof base[3][key] === 'string');
      if (missing) assert.equal(render(bundles, locale, domain, missing, vars), expected(base[3][missing], vars), `${locale}/${domain} fallback`);
    }
  }
});
