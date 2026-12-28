import { mount,flushPromises } from '@vue/test-utils';
import { createPinia,setActivePinia } from 'pinia';
import { afterEach,beforeEach,describe,expect,it,vi } from 'vitest';
import ProjectVersionActions from '../components/shell/ProjectVersionActions.vue';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';
const {invoke}=vi.hoisted(()=>({invoke:vi.fn()}));
vi.mock('@tauri-apps/api/core',()=>({invoke}));
const sha='b'.repeat(64);
const lock={project_id:'p',base_revision:3,draft_seq:9};
function fixture(){
 const editor=useEditorStore(),session=useImportSessionStore();
 session.deckSha256=sha;
 session.sourceMissing=true;
 session.slides=[{page:1,title:'虚构',bodyText:'虚构',sourceNotes:'',hasChart:false,hasStaticizedAnimation:false,missingImage:true,sampleGenerated:false}];
 editor.loadStressFixture(1);editor.projectId='p';editor.activeRevision=3;editor.draftSeq=9;
 const units=editor.units.map(u=>({...u}));
 const receipt=(revision:number,seq:number,deck:unknown=null,reviewed_ids:string[]=[])=>({
  ok:true,revision,draft_seq:seq,data:{project:{id:'p',active_rev:revision,source_sha:sha},
  draft:{source_sha256:sha,page_count:1,units},read_only:false,
  workspace:{reviewed_ids,last_step:'script'},deck}
 });
 return {editor,session,view:mount(ProjectVersionActions),receipt};
}
describe('saved course revision controls',()=>{
 beforeEach(()=>{setActivePinia(createPinia());invoke.mockReset();(window as any).__TAURI_INTERNALS__={};});
 afterEach(()=>{delete (window as any).__TAURI_INTERNALS__;});
 it('explicit new-version confirmation sends scoped fork, preserves old narration and accepts only new revision with cleared approvals',async()=>{
  const {view,receipt}=fixture();
  await view.findAll('button').find(b=>b.text()==='创建新版本')!.trigger('click');
  expect(invoke).not.toHaveBeenCalled();
  invoke.mockResolvedValueOnce(receipt(4,1));
  await view.findAll('button').find(b=>b.text()==='确认复制到新版本')!.trigger('click');await flushPromises();
  expect(invoke).toHaveBeenLastCalledWith('project_fork_revision',{req:expect.objectContaining({...lock,body:{}})});
  expect(view.emitted('restore')?.[0]?.[1]).toBe(1);
  view.unmount();
 });
 it('reopens history and recovers through the native picker only; does not sign, write media, or restore editing',async()=>{
  const {view}=fixture();
  const click=async(label:string)=>{await view.findAll('button').find(b=>b.text()===label)!.trigger('click');await flushPromises();};
  const ack=(data:unknown)=>({ok:true,revision:3,draft_seq:9,data});
  invoke.mockResolvedValueOnce(ack([]));await click('查看导出历史');
  invoke.mockResolvedValueOnce(ack(true)).mockResolvedValueOnce(ack([{delivered_at:'2026-12-27T11:00:00Z',version:3,seq:9,files:['course.mp4','course.srt'],delivery_name:'虚构交付_v2'}]));
  await click('核对已写出的交付包并补记（不重写文件）');
  expect(invoke.mock.calls.map(c=>c[0])).toEqual(['project_delivery_history','export_recover_history','project_delivery_history']);
  expect(view.text()).toContain('虚构交付_v2');expect(view.emitted('restore')).toBeUndefined();view.unmount();
 });
 it('rebinds only matching original source on the same version without replacing narration',async()=>{
  const {view,receipt}=fixture();
  const nativeDeck={snapshot:{sha256:sha},page_count:1};
  invoke.mockResolvedValueOnce(receipt(3,10,nativeDeck));
  const file=new File([new Uint8Array([1,2,3])],'original.pptx');
  const input=view.get('input[type=file]');
  Object.defineProperty(input.element,'files',{value:[file],configurable:true});
  await input.trigger('change');await flushPromises();
  expect(invoke).toHaveBeenCalledWith('project_rebind_source',{req:expect.objectContaining({
    ...lock,body:{file_name:'original.pptx',bytes_base64:'AQID',expected_source_sha256:sha}
  })});
  expect(view.emitted('restore')?.[0]?.[1]).toBe(10);
  view.unmount();
 });
 it('reads only native delivery history and discards old scope or absolute file paths',async()=>{
  const {view,editor}=fixture();
  invoke.mockResolvedValueOnce({ok:true,revision:3,draft_seq:9,data:[]});
  await view.findAll('button').find(b=>b.text()==='查看导出历史')!.trigger('click');await flushPromises();
  expect(view.text()).toContain('暂无本机导出历史');
  expect(invoke).toHaveBeenCalledWith('project_delivery_history',{req:expect.objectContaining({...lock,body:{}})});
  await view.findAll('button').find(b=>b.text()==='收起导出历史')!.trigger('click');
  const row={delivered_at:'2026-12-23T11:00:00Z',version:2,seq:3,files:['course.mp4','chapters/one.mp4'],delivery_name:'历史交付'};
  invoke.mockResolvedValueOnce({ok:true,revision:3,draft_seq:9,data:[row]});
  await view.findAll('button').find(b=>b.text()==='查看导出历史')!.trigger('click');await flushPromises();
  expect(view.text()).toContain('历史交付');
  expect(view.text()).toContain('R2 / 草稿 #3');
  expect(view.text()).toContain('chapters/one.mp4');
  editor.draftSeq=10;await flushPromises();
  expect(view.text()).not.toContain('历史交付');
  invoke.mockResolvedValueOnce({ok:true,revision:3,draft_seq:10,data:[{...row,files:['C:/secret.mp4']}]});
  await view.findAll('button').find(b=>b.text()==='查看导出历史')!.trigger('click');await flushPromises();
  expect(view.text()).not.toContain('secret.mp4');
  expect(view.text()).toContain('未取得当前项目有效的本机导出历史');
  view.unmount();
 });
 it('rejects old reviews or changed draft in a native reply and blocks unsaved operations',async()=>{
  const {view,editor,receipt}=fixture();
  await view.findAll('button').find(b=>b.text()==='创建新版本')!.trigger('click');
  invoke.mockResolvedValueOnce(receipt(4,1,null,[editor.units[0]!.id]));
  await view.findAll('button').find(b=>b.text()==='确认复制到新版本')!.trigger('click');await flushPromises();
  expect(view.emitted('restore')).toBeUndefined();
  expect(view.get('[role="alert"]').text()).toContain('清除旧审核');
  editor.saveState='dirty';await flushPromises();
  expect(view.findAll('button').find(b=>b.text()==='重绑原课件')!.attributes('disabled')).toBeDefined();
  expect(view.findAll('button').find(b=>b.text()==='创建新版本')!.attributes('disabled')).toBeDefined();
  view.unmount();
 });
});
