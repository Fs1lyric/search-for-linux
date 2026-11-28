(function () {
  if (window.__officeSwipe) return;
  window.__officeSwipe = true;

  var was = null, said = 0;
  // When each box, and the page itself, last moved sideways. Only
  // sideways: a page scrolled down a moment ago can still be swiped,
  // and so can one pinched in whose side bounces under the swipe
  // without its place changing.
  var moved = new WeakMap(), at = new WeakMap();
  function mark(el) {
    var root = el === document.documentElement, vv = window.visualViewport;
    var x = root ? (vv ? vv.pageLeft : window.scrollX) : el.scrollLeft;
    // A side bouncing past its edge is not moving along: held to it.
    var max = root ? document.documentElement.scrollWidth - (vv ? vv.width : window.innerWidth) : el.scrollWidth - el.clientWidth;
    x = Math.max(0, Math.min(Math.max(0, max), x));
    if (at.has(el) && Math.abs(at.get(el) - x) < 1) return;
    at.set(el, x);
    moved.set(el, Date.now());
  }
  window.addEventListener('scroll', function (e) {
    var t = e.target;
    mark(t === document || t === document.body ? document.documentElement : t);
  }, { passive: true, capture: true });
  if (window.visualViewport) {
    window.visualViewport.addEventListener('scroll', function () { mark(document.documentElement); }, { passive: true });
  }
  // The boxes under the pointer that scroll that way and are at their
  // edge: free only if they were resting there.
  var edges = [];

  function rootCanScroll() {
    var html = getComputedStyle(document.documentElement).overflowX;
    var body = document.body ? getComputedStyle(document.body).overflowX : 'visible';
    var effective = html === 'visible' ? body : html;
    return effective !== 'hidden' && effective !== 'clip';
  }

  function taken(e) {
    var el = e.target;
    if (el && el.nodeType !== 1) el = el.parentElement;
    while (el) {
      var root = el === document.documentElement || el === document.body;
      var can, left, max;
      var vv = window.visualViewport;
      if (root && vv && vv.scale > 1.01) {
        // Pinched in: what is on screen pans across the page even where
        // the page itself can't scroll sideways (overflow-x: hidden), so
        // that is taken until the edge, as in Safari.
        can = true;
        left = vv.pageLeft;
        max = (rootCanScroll() ? document.documentElement.scrollWidth : document.documentElement.clientWidth) - vv.width;
      } else if (root) {
        can = rootCanScroll();
        left = window.scrollX || 0;
        max = document.documentElement.scrollWidth - window.innerWidth;
      } else {
        var ox = getComputedStyle(el).overflowX;
        can = ox === 'auto' || ox === 'scroll';
        left = el.scrollLeft;
        max = el.scrollWidth - el.clientWidth;
      }
      if (can && max > 1) {
        if (e.deltaX > 0 ? left < max - 1 : left > 1) return true;
        edges.push(root ? document.documentElement : el);
      }
      el = el.parentElement;
    }
    return false;
  }

  function resting(edges) {
    var now = Date.now();
    return edges.every(function (el) { return now - (moved.get(el) || 0) > 400; });
  }

  function say(t) {
    var now = Date.now();
    if (t === was && now - said < 100) return;
    was = t; said = now;
    window.webkit.messageHandlers.officeScroll.postMessage({ side: t ? 'taken' : 'free' });
  }

  // A page that sets overscroll-behavior-x to none or contain on its
  // root has said a sideways scroll past its edge goes nowhere, Back
  // included, as Chrome reads it. Google Sheets does: its grid scrolls
  // in its own frames and doesn't always take the wheel event, so a
  // swipe at column A, or one its handler let through, went back (idea 990).
  function rootHolds() {
    var b = getComputedStyle(document.documentElement).overscrollBehaviorX;
    return b === 'none' || b === 'contain';
  }

  window.addEventListener('wheel', function (e) {
    if (Math.abs(e.deltaX) <= Math.abs(e.deltaY)) return;
    edges = [];
    if (rootHolds()) return say(true);
    if (taken(e)) return say(true);
    var those = edges;
    // A whiteboard or a map pans with its own wheel handler and nothing
    // under it has overflow to scroll. Its preventDefault is its claim,
    // as Safari and Chrome read it; it can only be seen once every
    // handler has run, and this one runs first. A box's scroll event
    // comes with the next frame, so that is waited for too.
    setTimeout(function () { say(e.defaultPrevented || !resting(those)); }, 50);
  }, { passive: true, capture: true });
})();
