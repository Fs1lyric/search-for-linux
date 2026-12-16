(function () {
  if (window.__officeSwipe) return;
  window.__officeSwipe = true;

  var was = null, said = 0;
  // When each box, and the page itself, last moved sideways. Only
  // sideways: a page scrolled down a moment ago can still be swiped,
  // and so can one pinched in whose side bounces under the swipe
  // without its place changing.
  // Each box's sideways place as last read, unclamped: a scroll that
  // left it where it was (every scroll down a page) is done with before
  // the box's width is asked for, which lays the page out.
  var moved = new WeakMap(), at = new WeakMap(), raw = new WeakMap();
  function mark(el) {
    var root = el === document.documentElement, vv = window.visualViewport;
    var x = root ? (vv ? vv.pageLeft : window.scrollX) : el.scrollLeft;
    if (raw.has(el) && raw.get(el) === x) return;
    raw.set(el, x);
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
  function rootCanScroll() {
    var html = getComputedStyle(document.documentElement).overflowX;
    var body = document.body ? getComputedStyle(document.body).overflowX : 'visible';
    var effective = html === 'visible' ? body : html;
    return effective !== 'hidden' && effective !== 'clip';
  }

  function taken(e, edges) {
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
  // Only sideways, though: the same word for both ways, as in
  // `html, body { overscroll-behavior: none }`, is a page that doesn't
  // want to bounce, and Safari still swipes there (idea 1249).
  function rootHolds() {
    var s = getComputedStyle(document.documentElement);
    var held = function (b) { return b === 'none' || b === 'contain'; };
    return held(s.overscrollBehaviorX) && !held(s.overscrollBehaviorY);
  }

  // Listened for only while a swipe may be going on: armed by the app
  // as a gesture first leans sideways (PageView.armSwipe), and let go
  // by itself `keep` ms after the last. A wheel
  // listener, even a passive one, has WebKit send every wheel event to
  // the page's main thread, hit-test it and hand it out, and keep the
  // page's event regions up to date as it scrolls: two thirds of what a
  // page in Search spent scrolling over the same page in a bare
  // WKWebView.
  var armed = false, rest = 0;
  function disarm() {
    armed = false;
    window.removeEventListener('wheel', onWheel, { passive: true, capture: true });
  }
  window.__officeSwipeArm = function (keep) {
    clearTimeout(rest);
    if (!keep) { if (armed) disarm(); return; }
    if (!armed) { armed = true; window.addEventListener('wheel', onWheel, { passive: true, capture: true }); }
    rest = setTimeout(disarm, keep);
  };
  function onWheel(e) {
    if (Math.abs(e.deltaX) <= Math.abs(e.deltaY)) return;
    if (rootHolds()) return say(true);
    // Keep edge boxes just for this event's delayed check. Holding
    // the last ones between gestures kept a removed view alive.
    var edges = [];
    if (taken(e, edges)) return say(true);
    // A whiteboard or a map pans with its own wheel handler and nothing
    // under it has overflow to scroll. Its preventDefault is its claim,
    // as Safari and Chrome read it; it can only be seen once every
    // handler has run, and this one runs first. A box's scroll event
    // comes with the next frame, so that is waited for too.
    setTimeout(function () { say(e.defaultPrevented || !resting(edges)); }, 50);
  }
})();
