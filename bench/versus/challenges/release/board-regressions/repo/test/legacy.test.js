import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { Board, nextDate, occurrences, parseQuery, labelCounts, dependents } from '../src/index.js';

const admin = {id:'maya',role:'admin'};
const member = {id:'maya',role:'member'};
const other = {id:'sam',role:'member'};
const task = (id, extra={}) => ({id,title:`Work ${id}`,owner:'maya',...extra});
const fixture = JSON.parse(readFileSync(new URL('../fixtures/board.json',import.meta.url)));

test('board lifecycle, blockers, visibility and events', () => {
  const b = new Board();
  b.add(task('a'),member,0);
  b.add(task('b',{depends:['a'],private:true}),member,1);
  assert.deepEqual(b.blockers('b',member),['a']);
  assert.deepEqual(b.ready(member).map(x=>x.id),['a']);
  assert.throws(()=>b.get('b',other),/not found/);
  assert.throws(()=>b.remove('a',member),/missing dependency/);
  b.update('a',{status:'done'},member,2);
  assert.deepEqual(b.ready(member).map(x=>x.id),['b']);
  assert.deepEqual(b.log(admin).map(x=>x.action),['add','add','update']);
  assert.throws(()=>b.update('a',{title:'no'},other),/permission/);
});

test('query parsing, labels and ordering', () => {
  assert.deepEqual(parseQuery('label:"release train" owner:maya').map(x=>x.value),['release train','maya']);
  const b = new Board();
  b.add(task('c',{title:'Plan release',labels:['release']}),admin);
  b.add(task('a',{title:'Plan build',labels:['build']}),admin);
  assert.deepEqual(b.list(admin,'plan',{sort:'id'}).items.map(x=>x.id),['a','c']);
  assert.deepEqual(labelCounts(b.export(admin)),[{label:'build',count:1},{label:'release',count:1}]);
  assert.throws(()=>b.list(admin,'other:value'),/unknown/);
});

test('ordinary recurrence, snapshot and export', () => {
  assert.equal(nextDate('2024-01-15','month',330),'2024-02-15');
  assert.deepEqual(occurrences('2024-02-28','day',3,-300),['2024-02-28','2024-02-29','2024-03-01']);
  const b = new Board(); b.restore(fixture,admin);
  assert.equal(b.get('ship',admin).title,'Ship client');
  assert.deepEqual(dependents('build',b.export(admin)),['ship']);
  assert.equal(b.save(admin).tasks.length,3);
});
