(function () {
  var held = window.__officeStilled || [];
  window.__officeStilled = null;
  held.forEach(function (el) {
    if (!el.paused || !el.isConnected) return;
    var played = el.play();
    if (played && played.catch) played.catch(function () {});
  });
  return held.length;
})()
