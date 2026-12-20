import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, writeFileSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';
import { Board, nextDate, occurrences } from '../src/index.js';

const admin = {id:'amy',role:'admin'};
const member = {id:'amy',role:'member'};
const viewer = {id:'amy',role:'viewer'};
const task = (id, extra={}) => ({id,title:`Card ${id}`,owner:'amy',...extra});

test('negative conjunctions and tie-breaks through paged board API', () => {
  const b = new Board();
  for (const [id,labels] of [['z',['hot']],['a',['hot']],['m',['cold']],['b',['hot']]]) b.add(task(id,{labels,priority:4}),admin);
  assert.deepEqual(b.list(admin,'-label:cold -title:"Card z"',{sort:'priority',direction:'desc',limit:1,offset:1}).items.map(x=>x.id),['b']);
  assert.deepEqual(b.list(admin,'label:hot -owner:amy').items,[]);
  assert.deepEqual(b.list(admin,'-status:done',{sort:'priority'}).items.map(x=>x.id),['a','b','m','z']);
});

test('recurrences respect month end, leap year and offsets', () => {
  assert.equal(nextDate('2023-01-31','month',840),'2023-02-28');
  assert.equal(nextDate('2024-01-31','month',-840),'2024-02-29');
  assert.equal(nextDate('2024-03-31','month',0),'2024-04-30');
  assert.deepEqual(occurrences('2024-01-31','month',3),['2024-01-31','2024-02-29','2024-03-29']);
});

test('cycles rejected, diamonds allowed, failures preserve state', () => {
  const b = new Board(); for (const row of [task('a'),task('b',{depends:['a']}),task('c',{depends:['a']}),task('d',{depends:['b','c']})]) b.add(row,admin);
  const before=b.save(admin); assert.throws(()=>b.update('a',{depends:['d']},admin),/cycle/);
  assert.deepEqual(b.save(admin),before);
});

test('access and canonical labels across SDK and export', () => {
  const b = new Board(); b.add(task('a',{labels:[' Bug ','bug','BUG','Ops','ops']}),admin);
  assert.deepEqual(b.export(viewer)[0].labels,['bug','ops']);
  assert.throws(()=>b.add(task('x'),viewer),/permission/);
  assert.throws(()=>b.remove('a',viewer),/permission/);
  b.update('a',{title:'allowed'},member);
});

test('batch validation failures do not affect journal, undo or revision', () => {
  const b = new Board(); b.add(task('old'),admin); const before = b.save(admin);
  assert.throws(()=>b.import([task('good'), task('bad',{depends:['missing']})],admin,1));
  assert.deepEqual(b.save(admin),before);
  b.undo(admin,1); assert.equal(b.list(admin).total,0);
});

test('undo copies nested state, restore keeps revision and conflict checks zero', () => {
  const b = new Board(); b.add(task('a',{labels:['old']}),admin);
  b.update('a',{title:'new',labels:['new']},admin); b.undo(admin);
  assert.equal(b.get('a',admin).title,'Card a'); assert.deepEqual(b.get('a',admin).labels,['old']);
  const saved=b.save(admin); const restored=new Board(); restored.restore(saved,admin);
  assert.equal(restored.revision,3);
  assert.throws(()=>restored.add(task('b'),admin,0),/revision conflict/);
  const before=restored.save(admin); assert.throws(()=>restored.restore({...before,tasks:[task('x',{depends:['none']})]},admin));
  assert.deepEqual(restored.save(admin),before);
});

test('CLI obeys filtering and saved revision', () => {
  const dir=mkdtempSync(join(tmpdir(),'board-'));
  try {
    const b=new Board(); b.add(task('a',{labels:['red']}),admin); b.add(task('b',{labels:['blue']}),admin);
    const req=join(dir,'req.json'); const out=join(dir,'state.json');
    writeFileSync(req,JSON.stringify({actor:admin,snapshot:b.save(admin),query:'-label:red',saveTo:out}));
    const run=spawnSync(process.execPath,['src/cli.js','list',req],{encoding:'utf8'});
    assert.equal(run.status,0,run.stderr); assert.deepEqual(JSON.parse(run.stdout).result.items.map(x=>x.id),['b']);
    assert.equal(JSON.parse(readFileSync(out,'utf8')).revision,2);
  } finally { rmSync(dir,{recursive:true,force:true}); }
});


test('early years and revision capacity edge cases', () => {
  assert.equal(nextDate('0001-01-31','month',840),'0001-02-28');
  assert.equal(nextDate('0099-12-31','day',-840),'0100-01-01');
  const b = new Board();
  b.restore({version:1,revision:Number.MAX_SAFE_INTEGER-1,tasks:[],events:[]},admin);
  const before=b.save(admin);
  assert.throws(()=>b.import([task('a'),task('b')],admin));
  assert.deepEqual(b.save(admin),before);
});
