(() => {
    const key = Symbol.for('aeris.elementPicker');
    const registry = document as typeof document & {[key]?: () => void};
    if (registry[key]) { registry[key](); return null; }
    const badge = document.createElement('div');
    const shapes=ALLOW_SHAPES, undo=shapes && CAN_UNDO;
    const shadow = badge.attachShadow({mode:'open'});
    const css=document.createElement('style'); css.textContent=BROWSER_KEYCAP_STYLE + '.silune-keys{pointer-events:auto}'; shadow.append(css);
    shadow.append(shapes ? 'Click to hide · Drag to move · Drag an edge to resize · ' : 'Click an item to hide it · ');
    const keyHint=(chord:string,meaning:string)=>{const b=document.createElement('button'); b.dataset.siluneKeys=chord; b.dataset.tip=meaning; shadow.append(b,meaning);};
    keyHint('Esc',' to cancel');
    if (undo) {shadow.append(' · ');keyHint('Ctrl+Z',' to undo the last move or resize');}
    const feedback = document.createElement('span');
    feedback.setAttribute('aria-live', 'polite');
    const help = ' · ↑/↓ Select parent or child · Alt Hide similar';
    feedback.textContent = help;
    shadow.append(feedback);
    Object.assign(badge.style, {position:'fixed', bottom:'18px', left:'50%', transform:'translateX(-50%)', zIndex:'2147483647',
        maxWidth:'calc(100vw - 28px)'});
    badge.style.cssText += BROWSER_HINT_STYLE;
    const border = document.createElement('div');
    border.style.cssText = BROWSER_SELECTION_STYLE + 'z-index:2147483646;outline:2px solid Highlight';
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
    function family(el: Element) {
        return CSS.escape(el.localName) + [...el.classList].slice(0, 4).map(c => '.' + CSS.escape(c)).join('');
    }
    function stable(el: Element) {
        if (el.id && document.querySelectorAll('#' + CSS.escape(el.id)).length === 1) return '#' + CSS.escape(el.id);
        for (const name of ['data-product-id', 'data-item-id', 'data-id', 'data-sku', 'data-testid', 'data-test', 'data-qa', 'data-cy']) {
            const value = el.getAttribute(name);
            if (!value || value.length > 160) continue;
            const selector = CSS.escape(el.localName) + '[' + name + '="' + CSS.escape(value) + '"]';
            if (document.querySelectorAll(selector).length === 1) return selector;
        }
        return '';
    }
    type Selection = {href: string; selector: string; identity?: string; shape?: number[]} | {href: string; undo: true};
    return new Promise<Selection | null>(resolve=>{
        const handlers=new AbortController();
        const options={capture:true,signal:handlers.signal};
        function finish(value: Selection | null) {
            handlers.abort();border.remove();badge.remove();delete registry[key];resolve(value);
        }
        registry[key]=()=>finish(null);
        BROWSER_KEYCAP_WIDGET(shadow, chord => finish(chord==='Esc' ? null : {href:location.href,undo:true}), handlers.signal);
        function usable(el: EventTarget | null): el is Element {return el instanceof Element && el!==badge && el!==document.body && el!==document.documentElement;}
        let hover: Element | null = null, outlined: Element | null = null, alt = false;
        const trail: Element[] = [];
        function outline(target: Element, similar: boolean) {
            const changed = outlined !== target || alt !== similar;
            outlined = target; alt = similar;
            const r = target.getBoundingClientRect(); border.hidden=false;
            Object.assign(border.style,{left:r.left+'px',top:r.top+'px',width:r.width+'px',height:r.height+'px'});
            if (!changed) return;
            if (!similar) {feedback.textContent = help; return;}
            const count = target.classList.length ? document.querySelectorAll(family(target)).length : 0;
            feedback.textContent = count > 1 ? ' · Hide all ' + count + ' similar items' : ' · No similar items here';
        }
        type Drag = {target: Element; rect: DOMRect; x: number; y: number; right: boolean; bottom: boolean};
        let drag: Drag | null = null;
        function delta(e: PointerEvent, drag: Drag){const dx=Math.round(e.clientX-drag.x),dy=Math.round(e.clientY-drag.y);
            return drag.right||drag.bottom?[0,0,drag.right?Math.max(1,Math.round(drag.rect.width+dx)):0,drag.bottom?Math.max(1,Math.round(drag.rect.height+dy)):0]:[dx,dy,0,0];}
        document.addEventListener('pointerdown',e=>{
            if(!e.isTrusted||e.button!==0||!usable(e.target))return;
            e.preventDefault();e.stopImmediatePropagation();
            if(!shapes || e.altKey)return;
            const target = hover === e.target && outlined ? outlined : e.target;
            const r=target.getBoundingClientRect();
            drag={target,rect:r,x:e.clientX,y:e.clientY,right:r.right-e.clientX<9,bottom:r.bottom-e.clientY<9};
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
            if(!usable(event.target)) {border.hidden=true;hover=outlined=null;trail.length=0;return;}
            if(hover !== event.target) {hover=event.target;trail.length=0;outline(hover,event.altKey);}
            else outline(outlined || hover,event.altKey);
        },options);
        document.addEventListener('click',event=>{
            if(!event.isTrusted || !usable(event.target)) return;
            event.preventDefault();event.stopImmediatePropagation();
            const target = hover === event.target && outlined ? outlined : event.target;
            const selector = family(target);
            if (event.altKey) {
                if (target.classList.length && document.querySelectorAll(selector).length > 1) {
                    finish({href:location.href,selector});
                } else feedback.textContent = ' · No similar items here';
                return;
            }
            const exact = stable(target);
            if (exact) {finish({href:location.href,selector:exact});return;}
            const identify = SILUNE_ELEMENT_IDENTITY;
            const identity = identify(target);
            if (!identity) {finish({href:location.href,selector:selectorFor(target)});return;}
            const candidates = document.querySelectorAll(selector);
            if ([...candidates].some(el => el !== target && identify(el) === identity)) {
                feedback.textContent = ' · These items have the same label. Select a more specific item or hold Alt to hide similar items.';
                return;
            }
            finish({href:location.href,selector,identity});
        },options);
        document.addEventListener('keydown',event=>{
            if (event.key==='Alt' && outlined) {outline(outlined,true);return;}
            if (outlined && !event.altKey && !event.ctrlKey && !event.metaKey && (event.key==='ArrowUp' || event.key==='ArrowDown')) {
                event.preventDefault();event.stopImmediatePropagation();
                if (event.key==='ArrowUp' && usable(outlined.parentElement)) {trail.push(outlined);outline(outlined.parentElement,false);}
                else if (event.key==='ArrowDown' && trail.length) outline(trail.pop(),false);
                return;
            }
            if(undo && event.isTrusted && !event.defaultPrevented && !event.isComposing && event.ctrlKey && !event.altKey && !event.shiftKey && !event.metaKey && event.key.toLowerCase()==='z'){
                if(document.designMode==='on' || event.composedPath().some(el=>el instanceof Element && ((el instanceof HTMLElement && el.isContentEditable) || el.matches('input,textarea,select,[role=textbox]') || el.localName.includes('-'))))return;
                event.preventDefault();event.stopImmediatePropagation();finish({href:location.href,undo:true});return;
            }
            if(event.key==='Escape'){event.preventDefault();event.stopImmediatePropagation();finish(null);}
        },options);
        document.addEventListener('keyup',event=>{if (event.key==='Alt' && outlined) outline(outlined,false);},options);
        window.addEventListener('pagehide',()=>finish(null),{once:true,signal:handlers.signal});
    });
})()
