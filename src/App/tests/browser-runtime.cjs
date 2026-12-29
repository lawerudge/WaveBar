// Offline production-script regressions: no browser profile, native host or network.
"use strict";
const vm = require("node:vm"), fs = require("node:fs"), path = require("node:path"), assert = require("node:assert/strict");
const dir = process.argv[2] || path.join(__dirname, "..", "res", "browser");
const script = name => fs.readFileSync(path.join(dir, name), "utf8");
const runs = [];
async function test(name, body) {
  try { await body(); runs.push({name, ok:true}); } catch (e) { runs.push({name, ok:false, error:e.message}); }
}
function page(host="open.spotify.com") {
  let scan=0, activeVideo=false;
  const listen={}, events=[], win={}; class Media { play(){} addEventListener() {} }
  const doc = {addEventListener:(name,f)=>listen[name]=f, querySelectorAll:()=>{scan++;return [{paused:!activeVideo,ended:false}];}, querySelector:()=>null};
  const ctx=vm.createContext({document:doc,window:{addEventListener:(n,f)=>win[n]=f,dispatchEvent:e=>events.push(JSON.parse(e.detail))},
    navigator:{mediaSession:{metadata:{title:"Local fixture",artist:"Generic"}}},location:{hostname:host,pathname:"/audio",search:"",hash:""},
    HTMLMediaElement:Media,URLSearchParams,CustomEvent:class {constructor(k,o){this.detail=o.detail}},setInterval:f=>{listen.tick=f;return 1;},clearInterval:()=>{listen.tick=()=>{};}});
  vm.runInContext(script("player.js"),ctx);
  const el=Object.assign(new Media(),{tagName:"AUDIO",paused:false,ended:false,muted:false,isConnected:true});
  return {el,events,tick:()=>listen.tick(),play:()=>listen.playing({target:el}),hide:()=>win.pagehide(),
    setVideo:b=>{activeVideo=b;},get scans(){return scan;}};
}
function worker() {
  const events={},ports=[],timers=new Map();let seq=0;
  const chrome={runtime:{getManifest:()=>({content_scripts:[{matches:["https://open.spotify.com/*"]}]}),onMessage:{addListener:f=>events.message=f},
    onInstalled:{addListener:f=>events.install=f},connectNative:()=>{ const p={sent:[],timesDisconnected:0,postMessage(x){this.sent.push(x);},
      disconnect(){this.timesDisconnected++;},onDisconnect:{addListener:f=>{p.finishDisconnect=f;}}};ports.push(p);return p;}},
    action:{onClicked:{addListener:f=>events.click=f}}};
  vm.runInNewContext(script("worker.js"),{chrome,URL,setTimeout:f=>{timers.set(++seq,f);return seq;},clearTimeout:id=>timers.delete(id)});
  return {ports,send:title=>events.message({title,artist:"Fixture"},{frameId:0,tab:{id:3},url:"https://open.spotify.com/"}),
    lastTimer:()=>[...timers.values()].at(-1)};
}
(async()=>{
  await test("inactive page: 120 heartbeat ticks, no video DOM scans",()=>{const p=page();for(let i=0;i<120;i++)p.tick();assert.equal(p.scans,0);assert.equal(p.events.at(-1).title,"");});
  await test("pausing or clearing a track sends metadata clear without scans",()=>{const p=page();p.play();assert.equal(p.events.at(-1).title,"Local fixture");const base=p.scans;p.el.paused=true;p.tick();assert.equal(p.events.at(-1).title,"");p.hide();p.tick();assert.equal(p.scans,base);});
  await test("active audio still yields to playing video on a normal music host",()=>{const p=page();p.play();p.setVideo(true);p.tick();assert.equal(p.events.at(-1).title,"");p.setVideo(false);p.tick();assert.equal(p.events.at(-1).title,"Local fixture");});
  await test("YouTube Music uses its existing video exception without scanning DOM",()=>{const p=page("music.youtube.com");p.el.tagName="VIDEO";p.setVideo(true);p.play();p.tick();assert.equal(p.scans,0);assert.equal(p.events.at(-1).title,"Local fixture");});
  await test("late disconnect from the old native port cannot clear the new port",async()=>{const w=worker();await w.send("first");const a=w.ports[0];w.lastTimer()();assert.equal(a.timesDisconnected,1);await w.send("second");const b=w.ports[1];a.finishDisconnect();await w.send("third");assert.equal(w.ports.length,2);assert.equal(b.sent.at(-1).title,"third");});
  await test("stale idle callback cannot disconnect an active replacement connection",async()=>{const w=worker();await w.send("old");const stale=w.lastTimer();w.ports[0].finishDisconnect();await w.send("new");const next=w.ports[1];stale();assert.equal(next.timesDisconnected,0);await w.send("still current");assert.equal(w.ports.length,2);});
  await test("current idle connection disconnects once; empty message does not reconnect",async()=>{const w=worker();await w.send("");assert.equal(w.ports.length,0);await w.send("x");const cur=w.ports[0];w.lastTimer()();cur.finishDisconnect();await w.send("");assert.equal(w.ports.length,1);assert.equal(cur.timesDisconnected,1);});
  console.log(JSON.stringify(runs));process.exitCode=runs.every(r=>r.ok)?0:1;
})().catch(err=>{console.error(err);process.exitCode=2;});
