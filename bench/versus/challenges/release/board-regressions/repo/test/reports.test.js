import {test} from 'node:test';
import assert from 'node:assert/strict';
import { Board, rowsToCsv, rowsFromCsv, workload, dueReport, blockedReport, priorityReport, schedule, lateTasks, addBusinessDays, businessDaysBetween } from '../src/index.js';
const actor={id:'maya',role:'admin'};
const card=(id,extra={})=>({id,title:`Task ${id}`,owner:'maya',...extra});

test('spreadsheet round trip escapes commas, quotes and newlines', () => {
  const b=new Board(); b.add(card('a',{title:'Plan, "review"\nship',labels:['ops','build']}),actor);
  const encoded=rowsToCsv(b.export(actor));
  assert.match(encoded,/"Plan, ""review""\nship"/);
  const b2=new Board(); b2.import(rowsFromCsv(encoded),actor);
  assert.deepEqual(b2.export(actor),b.export(actor));
  assert.throws(()=>rowsFromCsv('bad,header\n'),/header/);
});

test('reporting and planning work with explicit holidays', () => {
  const b=new Board(); b.add(card('a',{due:'2025-01-06',priority:2}),actor);
  b.add(card('b',{depends:['a'],due:'2025-01-07'}),actor);
  const tasks=b.export(actor);
  assert.deepEqual(workload(tasks).owners,[{name:'maya',count:2}]);
  assert.deepEqual(dueReport(tasks,'2025-01-06').dueToday,['a']);
  assert.deepEqual(blockedReport(tasks),[{id:'b',blockers:['a']}]);
  assert.equal(priorityReport(tasks)[0].priority,2);
  assert.equal(addBusinessDays('2025-01-03',1,['2025-01-06']),'2025-01-07');
  assert.deepEqual(businessDaysBetween('2025-01-03','2025-01-07',['2025-01-06']),['2025-01-03','2025-01-07']);
  const plan=schedule(tasks,'2025-01-03',{a:1,b:1},['2025-01-06']);
  assert.equal(plan[1].finish,'2025-01-08');
  assert.deepEqual(lateTasks(plan,tasks),['a','b']);
});
