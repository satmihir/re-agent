import {test} from 'node:test';
import assert from 'node:assert/strict';
import {loadResources, pack, unpack} from '../src/pack.js';
import {render} from '../src/render.js';

const cases = [
 ['en-US','orders','placed',{id:'B7'},'Order B7 was placed.'],
 ['en-GB','orders','delivery.notice',{},'Your parcel is on its way.'],
 ['en-CA','orders','placed',{id:'B7'},'We received order B7.'],
 ['en-AU','orders','tracking.label',{id:'B7'},'Tracking: B7'],
 ['en-US','billing','paid',{amount:'$14'},'Payment of $14 received.'],
 ['en-GB','billing','tax.detail',{amount:'£2'},'VAT: £2'],
 ['en-CA','billing','quote',{reference:'Q2'},'Your reference is "Q2".'],
 ['en-AU','billing','tax.label',{},'GST included'],
 ['en-US','account','welcome',{name:'Ada'},'Welcome, Ada!'],
 ['en-GB','account','security.reset',{},'Reset your password'],
 ['en-CA','account','greeting',{name:'Ada'},'Hello Ada, welcome back.'],
 ['en-AU','account','profile.edit',{name:'Ada'},"Edit Ada's profile"],
 ['en-US','support','ticket',{id:'3'},'Case 3 is open.'],
 ['en-GB','support','hours.weekend',{},'Closed at weekends'],
 ['en-CA','support','ticket',{id:'3'},'Request 3 is open.'],
 ['en-AU','support','hours.weekdays',{start:'9',end:'5'},'Weekdays 9–5'],
 ['en-US','inventory','available',{store:'Oak'},'Available at Oak.'],
 ['en-GB','inventory','empty',{},'Currently unavailable.'],
 ['en-CA','inventory','stock.online',{count:9},'Online: 9'],
 ['en-AU','inventory','stock.notice',{},'Stock may change.'],
 ['en-US','orders','literal',{},'Use {code} at checkout.'],
 ['en-US','orders','items',{count:1},'1 item in your order'],
 ['en-US','orders','items',{count:0},'0 items in your order'],
 ['en-GB','orders','collect',{mode:'pickup',location:'Bath'},'Collect from Bath'],
 ['en-GB','orders','collect',{mode:'post',location:'Bath'},'Delivered to Bath'],
 ['en-CA','billing','method',{kind:'card'},'Paid by card'],
 ['en-CA','billing','method',{kind:'cash'},'Other payment'],
 ['en-AU','account','sessions',{count:1},'1 device connected'],
 ['en-AU','account','sessions',{count:3},'3 devices connected'],
 ['en-CA','orders','cancelled',{id:'Q'},'Order Q was cancelled.'],
 ['en-GB','billing','refund',{card:'42'},'Refund sent to 42.'],
 ['en-US','orders','cancelled',{id:'Q'},'Order Q was cancelled.'],
];
test('approved regional wording survives pack/unpack and locale fallback', () => {
  const archive = unpack(pack(loadResources()));
  for (const [locale, domain, key, args, expected] of cases) {
    assert.equal(render(archive, locale, domain, key, args), expected, `${locale}/${domain}/${key}`);
  }
  assert.equal(render(archive,'en-AU','orders','missing',{}), null);
});
