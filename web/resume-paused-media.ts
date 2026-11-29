(() => {
    for (const media of document.querySelectorAll<HTMLMediaElement>('audio[data-aeris-player-paused],video[data-aeris-player-paused]')) {
        delete media.dataset.aerisPlayerPaused;
        void media.play().catch(() => {});
    }
})();
