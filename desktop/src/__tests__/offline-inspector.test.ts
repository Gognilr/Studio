import {mount} from '@vue/test-utils';
import {createPinia,setActivePinia} from 'pinia';
import {it,expect} from 'vitest';
import Inspector from '../components/OfflineInspector.vue';
import {useEditorStore} from '../stores/editor';
import {useImportSessionStore} from '../stores/session';
import {createDemoSlides} from '../fixtures/demoCourse';
it('uses visible offline controls to create and revise a six-second question, configure a chapter and reject empty/duplicate triggers',async()=>{
 const pinia=createPinia();setActivePinia(pinia);const e=useEditorStore(),s=useImportSessionStore();s.demoMode=false;s.deckSha256='a'.repeat(64);s.slides=createDemoSlides().slice(0,4);e.loadFromSlides(s.slides);
 const v=mount(Inspector,{global:{plugins:[pinia]}});const click=async(text:string)=>{await v.findAll('button').find(b=>b.text()===text)!.trigger('click');};
 const input=(text:string)=>v.findAll('label').find(l=>l.text().startsWith(text))!.find('input,textarea,select');
 await click('保存问题与讲评');expect(v.get('[role=alert]').text()).toContain('题干');
 await input('题面').setValue('先核对什么？');await input('选项').setValue('登记表\n纸箱');await input('正确答案').setValue('登记表');
 await input('问题旁白').setValue('先核对什么？');await input('讲评旁白').setValue('先检查登记表。');await click('保存问题与讲评');
 expect(e.selectedUnit?.thinking_ms).toBe(6000);expect(e.selectedUnit?.card?.answer).toBeUndefined();
 await input('思考秒数').setValue(7);await click('保存问题与讲评');expect(e.selectedUnit?.thinking_ms).toBe(7000);
 e.selectPage(3);await click('分章');await input('章节标题').setValue('第二章');await click('从本页分章');expect(v.text()).toContain('第 3 页起 · 第二章');
 await click('板书');await input('板书标题').setValue('板书');await input('每行').setValue('短语｜不存在');await click('保存板书');expect(v.get('[role=alert]').text()).toContain('原句触发词');v.unmount();
});
