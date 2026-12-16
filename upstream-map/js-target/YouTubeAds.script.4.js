(function () {
  const host = location.hostname;
  if ({{YouTubeAds.hostList(YouTubeAds.hostsThisRun)}}.indexOf(host) < 0) return;
  if (host === 'youtube-nocookie.com' || host.endsWith('.youtube-nocookie.com')) return;

  function syncChoice() {
    const prefs = [...document.cookie.matchAll(/(?:^|;\s*)PREF=([^;]*)/g)].map(match => match[1]);
    if (prefs.length) window.webkit.messageHandlers.{{name}}.postMessage(prefs);
  }

  syncChoice();
  document.addEventListener('yt-navigate-start', syncChoice, true);
})();
