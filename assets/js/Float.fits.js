(function () {
  var wait = window.__officeFloatWait = { settled: false }, began = Date.now();
  (function frame() {
    if (window.__officeFloatWait !== wait || Date.now() - began > 3000) return;
    var on = document.documentElement.classList.contains('office-floating');
    if (on && Math.abs(innerWidth - {{width}}) <= 2 && Math.abs(innerHeight - {{height}}) <= 2) {
      wait.settled = true;
      return;
    }
    requestAnimationFrame(frame);
  })();
  return true;
})();
