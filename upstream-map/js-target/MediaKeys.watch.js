(function () {
  if (window.__officeMedia) return;
  // Played here at some point: only these were ever the Now Playing one.
  // Held: muted here, to be unmuted when they play.
  var played = new WeakSet(), held = new WeakSet(), watched = new WeakSet(), told = false;
  function plays(e) {
    // Only the element's own play counts: a page's synthetic 'play'
    // event neither marks it as played nor unmutes what Search holds.
    if (!e.isTrusted) return;
    var el = e.target;
    played.add(el);
    if (held.has(el)) { held.delete(el); el.muted = false; }
  }
  function unhold(e) {
    // A reused player moving to the next track (a playlist in a background
    // tab) gets its sound back before play() runs, so WebKit never sees a
    // muted video trying to start behind another tab.
    if (!e.isTrusted) return;
    var el = e.target;
    if (held.has(el)) { held.delete(el); el.muted = false; }
  }
  function changed(e) {
    // Unmuted by the page, or its controls, while held: theirs wins.
    if (held.has(e.target) && !e.target.muted) held.delete(e.target);
  }
  window.__officeMedia = function () {
    document.querySelectorAll('audio, video').forEach(function (el) {
      if (!el.paused || el.muted || held.has(el) || !played.has(el) || el.webkitPresentationMode === 'picture-in-picture') return;
      held.add(el);
      // Its own ears too: taken out of the page, or the page's listeners
      // wiped by document.open(), it still hears its play.
      if (!watched.has(el)) {
        watched.add(el);
        el.addEventListener('play', plays, true);
        el.addEventListener('emptied', unhold, true);
        el.addEventListener('loadstart', unhold, true);
        el.addEventListener('volumechange', changed, true);
      }
      el.muted = true;
    });
  };
  document.addEventListener('play', function (e) {
    if (!e.isTrusted) return;
    plays(e);
    // A frame below the page says once that it plays, to be looked in.
    if (!told && window.top !== window) {
      told = true;
      var relay = window.webkit && webkit.messageHandlers && webkit.messageHandlers.officeMedia;
      if (relay) relay.postMessage('plays');
    }
  }, true);
  document.addEventListener('emptied', unhold, true);
  document.addEventListener('loadstart', unhold, true);
  document.addEventListener('volumechange', changed, true);
  // The page's own document says whether a video of its own is playing,
  // each time that changes: leaving the tab then reaches for the
  // floating window only when there is something to float (see
  // Browser.lift). A muted video plays without a sound, so the tab's
  // speaker can't tell. The same videos Isolate.on looks through.
  if (window.top !== window) return;
  var playing = false;
  function playback(e) {
    // WebKit pausing a silent video as its page goes out of sight is no
    // stop: it floats all the same (see Isolate.watch), and is read
    // again once the page can be seen.
    if (e && e.type === 'pause' && e.isTrusted && document.visibilityState === 'hidden') return;
    var now = false, videos = document.getElementsByTagName('video');
    for (var i = 0; i < videos.length; i++) {
      if (!videos[i].paused && !videos[i].ended) { now = true; break; }
    }
    if (now === playing) return;
    playing = now;
    var relay = window.webkit && webkit.messageHandlers && webkit.messageHandlers.officeMedia;
    if (relay) relay.postMessage(now ? 'playing' : 'still');
  }
  ['play', 'playing', 'pause', 'ended', 'emptied'].forEach(function (name) {
    document.addEventListener(name, playback, true);
  });
  document.addEventListener('visibilitychange', function () {
    if (document.visibilityState === 'visible') playback();
  }, true);
  // Back from the back-forward cache, the browser has forgotten: said again.
  window.addEventListener('pageshow', function (e) {
    if (!e.persisted) return;
    playing = null;
    playback();
  });
})();
