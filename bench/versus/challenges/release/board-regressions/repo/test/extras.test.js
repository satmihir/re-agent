import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { Board, Discussion, FileStore, eventFeed, eventCounts } from '../src/index.js';
const admin={id:'maya',role:'admin'};
const member={id:'sam',role:'member'};
const viewer={id:'sam',role:'viewer'};

test('discussion supports edits, tombstones and durable sequence numbers', () => {
  const d=new Discussion();
  assert.equal(d.add('a',member,' First ').sequence,1);
  assert.throws(()=>d.edit('a',1,viewer,'no'),/permission/);
  d.edit('a',1,member,'Updated');
  d.remove('a',1,admin);
  assert.deepEqual(d.list('a'),[]);
  const restored=new Discussion(); restored.restore(d.export());
  assert.equal(restored.add('a',member,'Second').sequence,2);
  assert.deepEqual(restored.list('a').map(x=>x.body),['Second']);
});

test('event feed returns a copy and pages by revision', () => {
  const b=new Board(); b.add({id:'a',title:'A',owner:'maya'},admin);
  b.update('a',{title:'B'},admin);
  const first=eventFeed(b.log(admin),{limit:1});
  assert.equal(first.next,1);
  first.events[0].action='changed';
  assert.equal(b.log(admin)[0].action,'add');
  assert.equal(eventFeed(b.log(admin),{after:first.next}).events[0].action,'update');
  assert.deepEqual(eventCounts(b.log(admin)),[{action:'add',count:1},{action:'update',count:1}]);
});

test('local file adapter writes readable snapshots atomically', () => {
  const dir=mkdtempSync(join(tmpdir(),'board-store-'));
  try {
    const file=new FileStore(join(dir,'board.json'),admin);
    const board=file.read(); board.add({id:'a',title:'A',owner:'maya'},admin);
    assert.equal(file.write(board,0),1);
    assert.equal(file.read().get('a',admin).title,'A');
  } finally { rmSync(dir,{recursive:true,force:true}); }
});
