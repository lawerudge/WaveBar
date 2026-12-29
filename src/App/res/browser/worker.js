const blocked=h=>h!=='music.youtube.com' && /(^|\.)(youtube\.com|youtube-nocookie\.com|youtu\.be|vkvideo\.ru|vkvideo\.com)$/.test(h);
let port, idle;
chrome.runtime.onMessage.addListener(async (data,sender)=>{
  if (!sender.tab || sender.frameId!==0 || !sender.url) return;
  const u=new URL(sender.url);
  if(u.protocol!=='https:' || blocked(u.hostname)) return;
  const origin=u.origin+'/*';
  const custom=!chrome.runtime.getManifest().content_scripts[0].matches.includes(origin);
  if(custom){
    // Only sites explicitly enabled by the user have registered content scripts.
    const id='site-'+u.hostname.replaceAll('.','-')+'-0';
    const scripts=await chrome.scripting.getRegisteredContentScripts({ids:[id]});
    if(!scripts.some(s=>s.matches.includes(origin))) return;
  }
  if (!port && !data.title) return;
  if (!port) {
    const opened=chrome.runtime.connectNative('app.wavebar.music');
    port=opened;
    opened.onDisconnect.addListener(()=>{
      void chrome.runtime.lastError;
      if(port!==opened) return; // A late disconnect must not clear its successor.
      clearTimeout(idle);idle=undefined;port=null;
    });
  }
  const current=port;
  current.postMessage({host:u.hostname,custom,tab:String(sender.tab.id),title:data.title,artist:data.artist});
  clearTimeout(idle);
  const timer=setTimeout(()=>{
    if(port!==current || idle!==timer) return;
    idle=undefined;port=null;current.disconnect();
  },10000);
  idle=timer;
});
chrome.action.onClicked.addListener(async tab=>{
  if(!tab.url) return;
  const u=new URL(tab.url);
  const origin=u.origin+'/*';
  if(u.protocol!=='https:' || blocked(u.hostname) || chrome.runtime.getManifest().content_scripts[0].matches.includes(origin)) return;
  const id='site-'+u.hostname.replaceAll('.','-');
  if(!await chrome.permissions.request({origins:[origin]})) return;
  const ids=[id+'-0',id+'-1'];
  if((await chrome.scripting.getRegisteredContentScripts({ids})).length){
    await chrome.scripting.unregisterContentScripts({ids});
    await chrome.permissions.remove({origins:[origin]});
  }else{
    await chrome.scripting.registerContentScripts(['ISOLATED','MAIN'].map((world,i)=>({
      id:ids[i],matches:[origin],world,js:[i?'player.js':'relay.js'],runAt:'document_start'
    })));
  }
});
// Preserve unrelated user-authorized sites when a formerly optional origin
// becomes built-in. Match our two registrations AND the exact origin; similarly
// spelled site ids alone are insufficient. Do not change any browser permissions.
chrome.runtime.onInstalled.addListener(async details=>{
  if(details.reason!=='update') return;
  try {
    const built=new Set(chrome.runtime.getManifest().content_scripts[0].matches);
    const entries=await chrome.scripting.getRegisteredContentScripts();
    const ids=entries.filter(s=>{
      if(!Array.isArray(s.matches)||s.matches.length!==1||!built.has(s.matches[0])) return false;
      const prefix='site-'+new URL(s.matches[0]).hostname.replaceAll('.','-');
      return s.id===prefix+'-0'||s.id===prefix+'-1';
    }).map(s=>s.id);
    if(ids.length) await chrome.scripting.unregisterContentScripts({ids});
  } catch { /* Per-world duplicate guards also protect the next page load. */ }
});
