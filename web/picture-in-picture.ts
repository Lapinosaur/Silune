(async () => {
    const automatic = AUTO_TRIGGER;
    if (document.pictureInPictureElement) {
        if (automatic) return 'open';
        await document.exitPictureInPicture();
        return "closed";
    }
    const area = (element: HTMLVideoElement) => {
        const r = element.getBoundingClientRect();
        return Math.max(0, Math.min(r.right, innerWidth) - Math.max(0, r.left))
             * Math.max(0, Math.min(r.bottom, innerHeight) - Math.max(0, r.top));
    };
    const videos = Array.from(document.querySelectorAll("video"))
        .filter(v => (!automatic || (!v.paused && !v.ended && !document.fullscreenElement)) && v.readyState >= 1 && v.videoWidth && !v.disablePictureInPicture)
        .sort((a,b) => Number(a.paused) - Number(b.paused) || area(b) - area(a));
    if (!document.pictureInPictureEnabled || !videos.length) return "unavailable";
    await videos[0].requestPictureInPicture();
    return document.pictureInPictureElement === videos[0] ? "open" : "unavailable";
})()
