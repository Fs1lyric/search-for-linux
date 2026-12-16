(function () {
  if (typeof window.requestIdleCallback === 'function') return;
  var pending = new Set();
  window.requestIdleCallback = function (callback) {
    var id = setTimeout(function () {
      pending.delete(id);
      var start = Date.now();
      callback({ didTimeout: false, timeRemaining: function () { return Math.max(0, 50 - (Date.now() - start)); } });
    }, 1);
    pending.add(id);
    return id;
  };
  window.cancelIdleCallback = function (id) {
    if (pending.delete(id)) clearTimeout(id);
  };
})();

