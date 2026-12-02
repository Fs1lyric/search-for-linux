(function () {
  var held = [];
  document.querySelectorAll('audio, video').forEach(function (el) {
    if (el.paused) return;
    held.push(el);
    el.pause();
  });
  window.__officeStilled = held;
  return held.length;
})()
