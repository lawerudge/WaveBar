(() => {
  const started=Symbol.for('wavebar.music.relay.init');
  if (globalThis[started]) return;
  Object.defineProperty(globalThis,started,{value:true});
window.addEventListener('wavebar-track', event=>{
  if (typeof event.detail !== 'string' || event.detail.length > 4096 || !chrome.runtime.id) return;
  try {
    const {title,artist} = JSON.parse(event.detail);
    if (typeof title==='string' && typeof artist==='string')
      chrome.runtime.sendMessage({title,artist}).catch(()=>{});
  } catch {}
});
})();
