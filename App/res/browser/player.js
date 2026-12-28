// Observe playback in the page itself. VK and SoundCloud can play detached Audio objects.
(() => {
  const started=Symbol.for('wavebar.music.player.init');
  if (globalThis[started]) return;
  Object.defineProperty(globalThis,started,{value:true});
  const host = location.hostname;
  const ytm = host === 'music.youtube.com';
  const watched = new WeakSet();
  let current, last = '', time = 0;
  const vk = /(^|\.)vk\.(com|ru)$/.test(host);
  const vkVideoPage = () => vk && [location.pathname,
    new URLSearchParams(location.search).get('z'),location.hash.slice(1)]
    .some(part=>/^\/?(?:video|clip|watch|live)/i.test(part||''));
  function report() {
    // An idle heartbeat must still clear stale metadata, but never needs a DOM scan.
    const valid = current && !current.paused && !current.ended && !current.muted &&
      (current.tagName === 'AUDIO' || ytm) && !vkVideoPage() &&
      (ytm || !Array.prototype.some.call(document.querySelectorAll('video'), v => !v.paused && !v.ended));
    const m = valid ? navigator.mediaSession?.metadata : null;
    const title = valid ? (m?.title || document.querySelector('.playbackSoundBadge__titleLink')?.title || '').slice(0,512) : '';
    const data = JSON.stringify({title,artist:title ? (m?.artist || '').slice(0,512) : ''});
    if (data !== last || (title && Date.now() - time > 2000)) {
      last = data; time = Date.now();
      window.dispatchEvent(new CustomEvent('wavebar-track', {detail:data}));
    }
  }
  function observe(el) {
    if (!(el instanceof HTMLMediaElement) || el === current) return;
    current = el;
    if (!watched.has(el)) {
      watched.add(el);
      el.addEventListener('playing',()=>observe(el));
      for (const event of ['playing','pause','ended','emptied']) el.addEventListener(event,report);
    }
    report();
  }
  document.addEventListener('playing', e=>observe(e.target),true);
  const play = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = function(...args) {
    const result = Reflect.apply(play,this,args);
    if (!this.isConnected) observe(this);
    return result;
  };
  window.addEventListener('pagehide',()=>{current=null;report()});
  setInterval(report,600);
})();
