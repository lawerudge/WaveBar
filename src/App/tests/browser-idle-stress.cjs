// Run actual WaveBar content script; deterministic scheduler, bounded one simulated hour per phase.
'use strict';
const assert=require('node:assert/strict'), vm=require('node:vm'), fs=require('node:fs'),path=require('node:path');
const input=process.argv[2]||path.join(__dirname,'..','res','browser','player.js');
const script=fs.readFileSync(input,'utf8');
function fixture(){
 let now=0,id=0,ticks=0,scans=0,activeVideo=false;const timers=new Map,docLs={},winLs={},sent=[];
 class Media {constructor(){this.handlers={};Object.assign(this,{tagName:'AUDIO',paused:true,ended:false,muted:false,isConnected:true})} addEventListener(n,f){(this.handlers[n]??=[]).push(f)} emit(n){if(n==='playing'&&this.isConnected)docLs.playing({target:this}); for(const f of [...(this.handlers[n]||[])]) f({target:this})} play(){return Promise.resolve()}}
 const ctx=vm.createContext({HTMLMediaElement:Media,URLSearchParams,Date:{now:()=>now},CustomEvent:class{constructor(n,o){this.detail=o.detail}},location:{hostname:'music.yandex.ru',pathname:'/',search:'',hash:''},navigator:{mediaSession:{metadata:{title:'Track A',artist:'Fixture'}}},document:{addEventListener:(n,f)=>docLs[n]=f,querySelectorAll:()=>{scans++;return [{paused:!activeVideo,ended:false}]},querySelector:()=>null},window:{addEventListener:(n,f)=>winLs[n]=f,dispatchEvent:e=>sent.push(JSON.parse(e.detail))}, setInterval:(f,ms)=>{let i=++id; timers.set(i,{f,ms,at:now+ms});return i},clearInterval:i=>timers.delete(i)});
 vm.runInContext(script,ctx);
 return {Media,ctx,sent,advance(ms){const end=now+ms;let count=0;while(timers.size){const t=[...timers.values()].sort((a,b)=>a.at-b.at)[0];if(t.at>end)break;now=t.at;t.at+=t.ms;t.f();ticks++;if(++count>6500)throw Error('unbounded callback count')}now=end;return count}, sleep(ms){now+=ms;for(const t of timers.values())t.at=now+t.ms},get timers(){return timers.size},get scans(){return scans},setVideo(v){activeVideo=v},hide(){winLs.pagehide()}};
}
// Sending through the unmodified worker after disconnect covers the active-source recovery route.
function sessionBridge(page) {
 const events={},ports=[],timers=new Map;let id=0,ip=0;
 const chrome={runtime:{getManifest:()=>({content_scripts:[{matches:['https://music.yandex.ru/*']}]}),onMessage:{addListener:f=>events.msg=f},onInstalled:{addListener:()=>{}},connectNative:()=>{const p={sent:[],onDisconnect:{addListener:f=>p.lost=f},disconnect:()=>{},postMessage:s=>p.sent.push(s)};ports.push(p);return p}},action:{onClicked:{addListener:()=>{}}}};
 vm.runInNewContext(fs.readFileSync(path.join(path.dirname(input),'worker.js'),'utf8'),{chrome,URL,setTimeout:f=>{timers.set(++id,f);return id},clearTimeout:id=>timers.delete(id)});
 return {ports,async pump(){for(;ip<page.sent.length;ip++)await events.msg(page.sent[ip],{tab:{id:5},frameId:0,url:'https://music.yandex.ru/'})}};
}
const p=fixture(),m={}; const ONE_H=3600000;
m.idleCallbacks=p.advance(ONE_H);assert.equal(p.sent.length,1);assert.equal(p.sent[0].title,'');assert.equal(p.scans,0);m.idleTimers=p.timers;
const a=new p.Media;a.paused=false;a.emit('playing');assert.equal(p.sent.at(-1).title,'Track A');assert.equal(p.timers,1);
m.activeCallbacks=p.advance(12000);m.activeMessages=p.sent.filter(v=>v.title==='Track A').length;
p.setVideo(true);p.advance(600);assert.equal(p.sent.at(-1).title,'');p.setVideo(false);p.advance(600);assert.equal(p.sent.at(-1).title,'Track A');
a.paused=true;a.emit('pause');assert.equal(p.sent.at(-1).title,'');m.pausedCallbacks=p.advance(ONE_H);m.pausedTimers=p.timers;
p.ctx.navigator.mediaSession.metadata.title='Track B';a.paused=false;a.emit('playing');assert.equal(p.sent.at(-1).title,'Track B');assert.equal(p.timers,1);p.advance(3000);assert.equal(p.sent.at(-1).title,'Track B');
for(let i=0;i<80;i++){a.paused=true;a.emit('pause');a.paused=false;a.emit('playing');assert.equal(p.timers,1)}a.ended=true;a.emit('ended');assert.equal(p.sent.at(-1).title,'');m.endedCallbacks=p.advance(ONE_H);
const b=new p.Media;b.isConnected=false;b.paused=false;b.play();b.emit('playing');assert.equal(p.sent.at(-1).title,'Track B');b.muted=true;p.advance(600);assert.equal(p.sent.at(-1).title,'');b.muted=false;p.advance(600);assert.equal(p.sent.at(-1).title,'Track B');
p.hide();assert.equal(p.sent.at(-1).title,'');m.pagehideCallbacks=p.advance(ONE_H);console.log(JSON.stringify(m));assert.equal(m.activeCallbacks,20);assert.equal(m.activeMessages,6);assert.ok(m.idleCallbacks<=1,'Dormant tabs should not poll repeatedly');assert.equal(m.pausedCallbacks+m.endedCallbacks+m.pagehideCallbacks,0,'Playback stopped: no recurring timers');

(async()=>{
const p=fixture(),w=sessionBridge(p);p.advance(600);const a=new p.Media;a.paused=false;a.emit('playing');await w.pump();assert.equal(w.ports.length,1);
p.ctx.document.hidden=true;p.ctx.document.visibilityState='hidden';p.ctx.document.pictureInPictureElement=a;p.advance(3000);await w.pump();assert.ok(w.ports[0].sent.length>=2);assert.equal(p.timers,1);
w.ports[0].lost();p.sleep(30*60*1000);p.advance(600);await w.pump();assert.equal(w.ports.length,2);assert.equal(w.ports.at(-1).sent.at(-1).title,'Track A');
a.paused=true;a.emit('pause');await w.pump();a.currentTime=47;p.ctx.navigator.mediaSession.metadata.title='Queued';p.advance(10000);await w.pump();assert.equal(w.ports.at(-1).sent.at(-1).title,'');
// SPA swaps nodes; stale pause/ended from the old one are not authority over a new source.
const b=new p.Media;b.paused=false;p.ctx.navigator.mediaSession.metadata.title='Current';b.emit('playing');a.ended=true;a.emit('ended');p.advance(3000);await w.pump();assert.equal(w.ports.at(-1).sent.at(-1).title,'Current');assert.equal(p.timers,1);
console.log('PASS hidden+PiP eligibility, paused metadata+seek, native reconnect after simulated sleep, old media event after SPA replacement');
})().catch(e=>{console.error(e);process.exitCode=1});
