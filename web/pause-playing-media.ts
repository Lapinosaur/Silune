(() => {
    for (const media of document.querySelectorAll<HTMLMediaElement>('audio,video')) {
        if (media.paused || media.ended) continue;
        media.dataset.aerisPlayerPaused = '';
        media.pause();
    }
})();
