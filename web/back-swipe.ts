(() => {
  const slot=Symbol.for('aeris.backSwipe');
  const registry = window as typeof window & {[slot]?: AbortController & {target: string}};
  const endpoint=SWIPE_TARGET;
  const current=registry[slot];
  if (current && current.target === endpoint && !current.signal.aborted) return;
  current?.abort();
  delete registry[slot];
  if (!endpoint) return;
  const ctl=Object.assign(new AbortController(), {target:endpoint});
  registry[slot]=ctl;
  let start: [number, number] | null = null;
  let badge: HTMLSpanElement | null = null;
  let total = 0, last = 0, fired = false;
  let timer: number | undefined;
  const clear=()=>{start=null;total=0;badge?.remove();badge=null;clearTimeout(timer);};
  const blocks=(e: Event)=>{
    if (document.fullscreenElement || getSelection()?.toString() || document.designMode==='on') return true;
    if ([document.documentElement,document.body].some(n=>n && n.scrollWidth>n.clientWidth+2)) return true;
    return e.composedPath().some(n=>n instanceof HTMLElement && (n.isContentEditable ||
      n.matches('input,textarea,select,canvas,iframe,[role="slider"],[role="listbox"],[role="combobox"],[role="menu"],:popover-open') ||
      n.scrollWidth>n.clientWidth+2 && /auto|scroll|overlay/.test(getComputedStyle(n).overflowX)));
  };
  const mark=()=>{
    if (!badge) {
      badge=document.createElement('span');
      badge.textContent='×';
      badge.setAttribute('aria-hidden','true');
      badge.style.cssText='all:initial!important;position:fixed!important;left:12px!important;top:45%!important;z-index:2147483646!important;pointer-events:none!important;' + BROWSER_HINT_STYLE;
      document.documentElement.append(badge);
    }
  };
  const finish=()=>{clear();if(!fired){fired=true;location.assign(endpoint);}};
  const opt={signal:ctl.signal,passive:false};
  ctl.signal.addEventListener('abort',clear,{once:true});
  addEventListener('touchstart',e=>{
    clear();
    if (!e.isTrusted || e.defaultPrevented || e.touches.length!==1 || blocks(e)) return;
    const t=e.touches[0];
    if(t.clientX<=36) start=[t.clientX,t.clientY];
  },opt);
  addEventListener('touchmove',e=>{
    if(!start || e.touches.length!==1 || e.defaultPrevented){clear();return;}
    const t=e.touches[0],dx=t.clientX-start[0],dy=Math.abs(t.clientY-start[1]);
    if(dy>17 && dy>dx/2){clear();return;}
    if(dx>18 && dx>dy*2 && e.cancelable){e.preventDefault();total=dx;mark();}
  },opt);
  addEventListener('touchend',e=>{if(e.isTrusted && e.touches.length===0 && total>=85){finish();}else{clear();}},opt);
  addEventListener('touchcancel',clear,opt);
  addEventListener('wheel',e=>{
    if(!e.isTrusted || !e.cancelable || e.defaultPrevented || e.ctrlKey || e.altKey || e.shiftKey ||
        e.deltaMode!==0 || e.deltaX>=-2 || -e.deltaX<Math.abs(e.deltaY)*2.5 || blocks(e)){clear();return;}
    const t=performance.now();if(t-last>140)clear();last=t;
    total-=e.deltaX;
    if(total>22){e.preventDefault();mark();}
    clearTimeout(timer);timer=setTimeout(clear,180);
    if(total>=115)finish();
  },opt);
})();
