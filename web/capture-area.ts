interface CaptureBox { x: number; y: number; width: number; height: number }
(() => new Promise<CaptureBox | null>(resolve => {
    const dialog = document.createElement('div');
    dialog.setAttribute('role','dialog');
    dialog.setAttribute('aria-label', 'Select a capture area or page element');
    dialog.style.cssText = 'position:fixed;z-index:2147483647;inset:0;margin:0;border:0;padding:0;width:100vw;height:100vh;max-width:100vw;max-height:100vh;background:transparent;cursor:crosshair;overflow:hidden';

    const mark = document.createElement('div');
    mark.style.cssText = 'position:fixed;pointer-events:none;border:2px solid #1666da;background:#347cff22;box-sizing:border-box';
    const hint=document.createElement('div');
    hint.style.cssText='position:fixed;top:14px;left:50%;transform:translateX(-50%);padding:8px 16px;font:13px system-ui;background:#242424;color:white;border-radius:18px;pointer-events:none';
    hint.textContent='Click an element or drag an area · Esc to cancel';
    dialog.append(mark,hint);
    (document.fullscreenElement || Array.from(document.querySelectorAll('dialog[open]')).at(-1) || document.documentElement).append(dialog);
    let start: {x: number; y: number} | undefined;
    let rect: Pick<DOMRect, 'left' | 'top' | 'right' | 'bottom'> | undefined;
    const below = (x: number, y: number) => {
        dialog.style.pointerEvents='none';
        const node=document.elementFromPoint(x,y);
        dialog.style.pointerEvents='';
        return node?.getBoundingClientRect();
    };
    const bounds=(e: PointerEvent)=>{
        const x=e.clientX, y=e.clientY;
        if (start && Math.hypot(x-start.x,y-start.y)>3)
            return {left:Math.min(x,start.x),top:Math.min(y,start.y),right:Math.max(x,start.x),bottom:Math.max(y,start.y)};
        return below(x,y);
    };
    const done = (value: CaptureBox | null) => {removeEventListener('keydown',cancel,true);dialog.remove();requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(value)));};
    const cancel=(e: KeyboardEvent)=>{if(e.key==='Escape'){e.preventDefault();e.stopImmediatePropagation();done(null);}};
    addEventListener('keydown',cancel,true);
    dialog.addEventListener('pointerdown',e=>{if(e.button===0){start={x:e.clientX,y:e.clientY};dialog.setPointerCapture(e.pointerId);}});
    dialog.addEventListener('pointermove',e=>{
        rect=bounds(e);if(!rect)return;
        Object.assign(mark.style,{left:rect.left+'px',top:rect.top+'px',width:rect.right-rect.left+'px',height:rect.bottom-rect.top+'px'});
    });
    dialog.addEventListener('pointerup',e=>{
        if(!start || e.button!==0)return;
        const r=bounds(e);if(!r){done(null);return;}
        const x=Math.max(0,r.left),y=Math.max(0,r.top);
        done({x:x+scrollX,y:y+scrollY,width:Math.min(innerWidth,r.right)-x,height:Math.min(innerHeight,r.bottom)-y});
    });
}))()
