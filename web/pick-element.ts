(() => {
    const key = Symbol.for('aeris.elementPicker');
    const registry = document as typeof document & {[key]?: () => void};
    if (registry[key]) { registry[key](); return null; }
    const badge = document.createElement('div');
    const shapes=ALLOW_SHAPES, undo=shapes && CAN_UNDO;
    badge.textContent = shapes ? 'Click to hide · Drag to move · Drag an edge to resize · Esc to cancel' : 'Click an item to hide it · Esc to cancel';
    if (undo) badge.textContent += ' · Ctrl+Z to undo the last move or resize';
    Object.assign(badge.style, {position:'fixed', bottom:'18px', left:'50%', transform:'translateX(-50%)', zIndex:'2147483647',
        padding:'9px 14px', borderRadius:'10px', pointerEvents:'none', background:'#222', color:'white', font:'13px "Segoe UI",sans-serif'});
    const border = document.createElement('div');
    Object.assign(border.style, {position:'fixed',zIndex:'2147483646',pointerEvents:'none',outline:'2px solid #4b88ed',background:'#568cf522'});
    document.documentElement.append(border,badge);
    function selectorFor(el: Element | null) {
        let path=[];
        while(el && el!==document.documentElement) {
            const tag=el.localName;
            if(el.id && document.querySelectorAll('#'+CSS.escape(el.id)).length===1) {
                path.unshift('#'+CSS.escape(el.id)); break;
            }
            let item=CSS.escape(tag);
            const classes=Array.from(el.classList).slice(0,3);
            if(classes.length) {
                const match=item+classes.map(c=>'.'+CSS.escape(c)).join('');
                if(document.querySelectorAll(match).length===1) {path.unshift(match);break;}
            }
            let n=1;
            for(let sib=el.previousElementSibling;sib;sib=sib.previousElementSibling) if(sib.localName===tag) n++;
            path.unshift(item+':nth-of-type('+n+')');el=el.parentElement;
        }
        return path.join(' > ');
    }
    type Selection = {href: string; selector: string; shape?: number[]} | {href: string; undo: true};
    return new Promise<Selection | null>(resolve=>{
        const handlers=new AbortController();
        const options={capture:true,signal:handlers.signal};
        function finish(value: Selection | null) {
            handlers.abort();border.remove();badge.remove();delete registry[key];resolve(value);
        }
        registry[key]=()=>finish(null);
        function usable(el: EventTarget | null): el is Element {return el instanceof Element && el!==document.body && el!==document.documentElement;}
        type Drag = {target: Element; rect: DOMRect; x: number; y: number; right: boolean; bottom: boolean};
        let drag: Drag | null = null;
        function delta(e: PointerEvent, drag: Drag){const dx=Math.round(e.clientX-drag.x),dy=Math.round(e.clientY-drag.y);
            return drag.right||drag.bottom?[0,0,drag.right?Math.max(1,Math.round(drag.rect.width+dx)):0,drag.bottom?Math.max(1,Math.round(drag.rect.height+dy)):0]:[dx,dy,0,0];}
        document.addEventListener('pointerdown',e=>{
            if(!shapes||!e.isTrusted||e.button!==0||!usable(e.target))return;
            const r=e.target.getBoundingClientRect();
            drag={target:e.target,rect:r,x:e.clientX,y:e.clientY,right:r.right-e.clientX<9,bottom:r.bottom-e.clientY<9};
            e.preventDefault();e.stopImmediatePropagation();
        },options);
        document.addEventListener('pointercancel',()=>{drag=null},options);
        document.addEventListener('pointerup',e=>{
            if(!drag)return;
            if(Math.hypot(e.clientX-drag.x,e.clientY-drag.y)>4){
                e.preventDefault();e.stopImmediatePropagation();
                window.addEventListener('click',suppress,{capture:true,once:true});
                function suppress(ev: MouseEvent){ev.preventDefault();ev.stopImmediatePropagation();}
                setTimeout(()=>window.removeEventListener('click',suppress,true),0);
                finish({href:location.href,selector:selectorFor(drag.target),shape:delta(e, drag)});
            }drag=null;
        },options);
        document.addEventListener('pointermove',event=>{
            if(drag){const [x,y,w,h]=delta(event, drag),r=drag.rect;Object.assign(border.style,{left:r.left+x+'px',top:r.top+y+'px',width:(w||r.width)+'px',height:(h||r.height)+'px'});return;}
            if(!usable(event.target)) {border.hidden=true;return;}
            const r=event.target.getBoundingClientRect();border.hidden=false;
            Object.assign(border.style,{left:r.left+'px',top:r.top+'px',width:r.width+'px',height:r.height+'px'});
        },options);
        document.addEventListener('click',event=>{
            if(!event.isTrusted || !usable(event.target)) return;
            event.preventDefault();event.stopImmediatePropagation();
            finish({href:location.href,selector:selectorFor(event.target)});
        },options);
        document.addEventListener('keydown',event=>{
            if(undo && event.isTrusted && !event.defaultPrevented && !event.isComposing && event.ctrlKey && !event.altKey && !event.shiftKey && !event.metaKey && event.key.toLowerCase()==='z'){
                if(document.designMode==='on' || event.composedPath().some(el=>el instanceof Element && ((el instanceof HTMLElement && el.isContentEditable) || el.matches('input,textarea,select,[role=textbox]') || el.localName.includes('-'))))return;
                event.preventDefault();event.stopImmediatePropagation();finish({href:location.href,undo:true});return;
            }
            if(event.key==='Escape'){event.preventDefault();event.stopImmediatePropagation();finish(null);}
        },options);
        window.addEventListener('pagehide',()=>finish(null),{once:true,signal:handlers.signal});
    });
})()
