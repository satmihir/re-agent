import { test } from 'node:test';
import assert from 'node:assert/strict';
import { Board, nextDate } from '../src/index.js';

const admin = {id:'maya',role:'admin'};
const viewer = {id:'maya',role:'viewer'};
const task = (id, extra={}) => ({id,title:`Work ${id}`,owner:'maya',...extra});

test('excluded query terms do not return the excluded cards', () => {
  const b = new Board(); b.add(task('a',{labels:['red']}),admin); b.add(task('b',{labels:['blue']}),admin);
  assert.deepEqual(b.list(admin,'-label:red').items.map(x=>x.id),['b']);
});

test('pagination has deterministic id ties', () => {
  const b = new Board(); for (const id of ['c','a','b']) b.add(task(id,{priority:3}),admin);
  assert.deepEqual(b.list(admin,'',{sort:'priority',offset:1,limit:1}).items.map(x=>x.id),['b']);
});

test('month recurrence clamps short months', () => {
  assert.equal(nextDate('2024-01-31','month',-300),'2024-02-29');
});

test('indirect dependency cycles are rejected', () => {
  const b = new Board(); b.add(task('a'),admin); b.add(task('b',{depends:['a']}),admin); b.add(task('c',{depends:['b']}),admin);
  assert.throws(()=>b.update('a',{depends:['c']},admin),/cycle/);
});

test('viewer cannot edit even their own task', () => {
  const b = new Board(); b.add(task('a'),admin);
  assert.throws(()=>b.update('a',{title:'changed'},viewer),/permission/);
});

test('labels deduplicate after normalization', () => {
  const b = new Board(); b.add(task('a',{labels:['Bug',' bug ']}),admin);
  assert.deepEqual(b.get('a',admin).labels,['bug']);
});

test('invalid import does not leave earlier rows behind', () => {
  const b = new Board();
  assert.throws(()=>b.import([task('a'),task('b',{depends:['missing']})],admin));
  assert.equal(b.list(admin).total,0); assert.equal(b.revision,0); assert.deepEqual(b.log(admin),[]);
});

test('undo restores the old title rather than a mutated alias', () => {
  const b = new Board(); b.add(task('a'),admin); b.update('a',{title:'Revised'},admin); b.undo(admin);
  assert.equal(b.get('a',admin).title,'Work a');
});

test('restored snapshot keeps revision', () => {
  const b = new Board(); b.add(task('a'),admin); const state=b.save(admin);
  const restored=new Board(); restored.restore(state,admin); assert.equal(restored.revision,1);
});

test('expected revision zero is not treated as absent', () => {
  const b = new Board(); b.add(task('a'),admin);
  assert.throws(()=>b.add(task('b'),admin,0),/revision conflict/);
});


test('early year calendar arithmetic retains the actual year', () => {
  assert.equal(nextDate('0004-01-31','month',0),'0004-02-29');
  assert.equal(nextDate('0099-12-31','day',0),'0100-01-01');
});

test('batch rejects revision exhaustion without partial commit', () => {
  const b = new Board();
  b.restore({version:1,revision:Number.MAX_SAFE_INTEGER-1,tasks:[],events:[]},admin);
  const before = b.save(admin);
  assert.throws(()=>b.import([task('a'),task('b')],admin));
  assert.deepEqual(b.save(admin),before);
});
