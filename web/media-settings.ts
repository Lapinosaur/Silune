(() => {
    const key=Symbol.for("search.mediaPreferences");
    const registry = window as typeof window & {[key]?: {wait: boolean; keys: boolean}};
    const bits={wait:WAIT_FOR_CLICK,keys:VIDEO_KEYS};
    if(registry[key]){Object.assign(registry[key],bits);return;}
    const prefs=registry[key]=bits;
    const started=new WeakSet<HTMLVideoElement>();
    function mark(event: Event){
        if(!event.isTrusted)return;
        const video=event.composedPath().find(el=>el instanceof HTMLVideoElement);
        if(video)started.add(video);
    }
    document.addEventListener("pointerdown",mark,true);
    document.addEventListener("keydown",mark,true);
    document.addEventListener("play",event=>{
        const video=event.target;
        if(prefs.wait && video instanceof HTMLVideoElement && !started.has(video) && !navigator.userActivation?.isActive){
            video.pause();
        }
    },true);
    let consumeSpaceUp=false;
    window.addEventListener("keyup",event=>{if(consumeSpaceUp && event.key===" "){consumeSpaceUp=false;event.preventDefault();event.stopImmediatePropagation();}},true);
    window.addEventListener("keydown",event=>{
        if(!prefs.keys || !event.isTrusted || event.defaultPrevented || event.altKey || event.metaKey || event.ctrlKey || event.shiftKey || document.fullscreenElement)return;
        const media=event.target;
        if(!(media instanceof HTMLMediaElement) || !media.controls)return;
        if(event.key===" "){consumeSpaceUp=true;if(media.paused || media.ended)media.play().catch(()=>{});else media.pause();}
        else if(event.key==="ArrowLeft" || event.key==="ArrowRight"){
            if(!Number.isFinite(media.duration))return;
            media.currentTime=Math.max(0,Math.min(media.duration,media.currentTime+(event.key==="ArrowLeft"?-5:5)));
        }else return;
        event.preventDefault();event.stopImmediatePropagation();
    },true);
})()
