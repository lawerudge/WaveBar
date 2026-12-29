// An offline Node fixture. No Chrome profile, registry, network or real player.
"use strict";
const vm=require("node:vm"),fs=require("node:fs"),path=require("node:path"),assert=require("node:assert/strict");
const dir=path.join(__dirname,"..","res","browser");
const source=name=>fs.readFileSync(path.join(dir,name),"utf8");
const manifest=JSON.parse(source("manifest.json")),ff=JSON.parse(source("firefox.json"));
const origins=manifest.content_scripts[0].matches;assert.equal(origins.length,32);
for(const m of [manifest,ff])for(const w of m.content_scripts){assert.deepEqual(w.matches,origins);assert.equal(w.all_frames??false,false);}
const retained="https://radio.example.org/*";
const previous=[{id:"site-open-spotify-com-0",matches:["https://open.spotify.com/*"]},{id:"site-open-spotify-com-1",matches:["https://open.spotify.com/*"]},{id:"site-radio-example-org-0",matches:[retained]},{id:"site-other-0",matches:["https://open.spotify.com/*"]},{id:"site-tidal-com-0",matches:["https://tidal-com.example.org/*"]}];
const events={},sent=[],unregistered=[];let requested=0;
const chrome={runtime:{id:"QA",getManifest:()=>manifest,onInstalled:{addListener:cb=>events.installed=cb},onMessage:{addListener:cb=>events.message=cb},connectNative:()=>({onDisconnect:{addListener:()=>{}},postMessage:x=>sent.push(x),disconnect:()=>{}})},action:{onClicked:{addListener:cb=>events.click=cb}},scripting:{getRegisteredContentScripts:async({ids}={})=>previous.filter(e=>!ids||ids.includes(e.id)),unregisterContentScripts:async({ids})=>unregistered.push(...ids)},permissions:{request:()=>{requested++;return false},remove:()=>{throw Error("must not change unrelated permissions")}}};
const context=vm.createContext({chrome,URL,setTimeout:()=>0,clearTimeout:()=>{}});
(async()=>{
vm.runInContext(source("worker.js"),context);
await events.installed({reason:"install"});assert.deepEqual(unregistered,[]);
await events.installed({reason:"update"});assert.deepEqual(unregistered.sort(),["site-open-spotify-com-0","site-open-spotify-com-1"]);
for(const pattern of origins){const url=pattern.slice(0,-1)+"test";const before=sent.length;await events.message({title:"Fixture",artist:"Artist"},{tab:{id:3},frameId:0,url});assert.equal(sent.length,before+1,url);const m=sent.at(-1);assert.equal(m.host,new URL(url).hostname);assert.equal(m.custom,false);assert.equal(m.title,"Fixture");assert.equal(m.artist,"Artist");}
const before=sent.length;
for(const url of ["https://www.youtube.com/watch","https://vkvideo.ru/watch","https://open.spotify.com.invalid/","http://open.spotify.com/"]){await events.message({title:"Fixture",artist:"Artist"},{tab:{id:3},frameId:0,url});}
await events.message({title:"Fixture",artist:"Artist"},{tab:{id:3},frameId:1,url:"https://open.spotify.com/"});
assert.equal(sent.length,before);
await events.message({title:"Fixture",artist:"Artist"},{tab:{id:3},frameId:0,url:"https://radio.example.org/"});
assert.equal(sent.length,before+1);assert.equal(sent.at(-1).custom,true);assert.equal(requested,0);
const relayListeners=[],reports=[];
const rctx=vm.createContext({window:{addEventListener:(type,f)=>relayListeners.push(f)},chrome:{runtime:{id:"QA",sendMessage:async m=>reports.push(m)}}});
vm.runInContext(source("relay.js"),rctx);vm.runInContext(source("relay.js"),rctx);assert.equal(relayListeners.length,1);relayListeners[0]({detail:'{"title":"sample","artist":"fixture"}'});assert.equal(reports.length,1);
let timers=0,monitors=0;class HTMLMediaElement{play(){return Promise.resolve()}}
const pctx=vm.createContext({location:{hostname:"open.spotify.com"},HTMLMediaElement,window:{addEventListener:()=>{}},document:{addEventListener:()=>{monitors++}},setInterval:()=>++timers});
vm.runInContext(source("player.js"),pctx);const initial=HTMLMediaElement.prototype.play;vm.runInContext(source("player.js"),pctx);
assert.equal(timers,1);assert.equal(monitors,1);assert.equal(initial,HTMLMediaElement.prototype.play);
function vkSample(host,path,search,hash,kind) {
    class Media {play(){} addEventListener(){}}
    const listeners={},results=[];
    const c=vm.createContext({location:{hostname:host,pathname:path,search,hash},URLSearchParams,HTMLMediaElement:Media,
      window:{addEventListener:()=>{},dispatchEvent:e=>results.push(JSON.parse(e.detail))},
      document:{addEventListener:(n,cb)=>listeners[n]=cb,querySelectorAll:()=>[],querySelector:()=>null},
      CustomEvent:class {constructor(n,o){this.detail=o.detail}},navigator:{mediaSession:{metadata:{title:"VK QA track",artist:"Fixture"}}},setInterval:()=>0,clearInterval:()=>{}});
    vm.runInContext(source("player.js"),c);
    const el=new Media();Object.assign(el,{tagName:kind,paused:false,ended:false,muted:false,isConnected:true});
    listeners.playing({target:el});return results.at(-1);
}
for (const host of ["vk.ru","vk.com"]) {
    assert.equal(vkSample(host,"/audio","","","AUDIO").title,"VK QA track");
    assert.equal(vkSample(host,"/music","","","AUDIO").artist,"Fixture");
    assert.equal(vkSample(host,"/video-123","","","AUDIO").title,"");
    assert.equal(vkSample(host,"/clips","","","AUDIO").title,"");
    assert.equal(vkSample(host,"/feed","?z=video123","","AUDIO").title,"");
    assert.equal(vkSample(host,"/music","","","VIDEO").title,"");
}
console.log("PASS: "+origins.length+" exact hosts in both worlds/browsers; mock metadata, exclusions, opt-in and update cleanup; duplicate scripts remain single in both worlds.");
})().catch(err=>{console.error(err);process.exitCode=1;});
