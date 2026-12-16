(function () {
  var video = document.querySelector('[data-office-float]')
    || document.querySelector('video');
  var canSkip = {{canSkip}};
  if (!video || !video.duration || !isFinite(video.duration)) return [0, true, canSkip];
  return [video.currentTime / video.duration, !video.paused, canSkip];
})();
