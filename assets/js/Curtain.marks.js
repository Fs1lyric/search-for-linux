if (!window.__officePrint) (function () {
  // Its kind, the picture it carries, and what it says, from the
  // document rather than the screen, so a hidden thing reads the same.
  window.__officePrint = function (el) {
    var media = /^(IMG|VIDEO|IFRAME)$/.test(el.tagName) ? el : el.querySelector('img,video,iframe');
    var src = media ? (media.getAttribute('src') || '').split('?')[0].slice(0, 200) : '';
    var text = (el.textContent || '').replace(/\s+/g, ' ').trim().slice(0, 160);
    return el.tagName.toLowerCase() + '\n' + src + '\n' + text;
  };
  var parts = function (print) {
    var at = print.indexOf('\n'), next = print.indexOf('\n', at + 1);
    return { tag: print.slice(0, at), src: print.slice(at + 1, next), text: print.slice(next + 1) };
  };
  var words = function (text) {
    var set = {};
    text.toLowerCase().split(' ').forEach(function (w) { if (w) set[w] = true; });
    return Object.keys(set);
  };
  // The same thing at the same place: of the same kind, and three
  // quarters of its words in common (a price or a date may move), or,
  // with no words at all, the same picture.
  var alike = function (el, print) {
    var was = parts(print), now = parts(window.__officePrint(el));
    if (was.tag !== now.tag) return false;
    if (!was.text || !now.text) return !was.text && !now.text && was.src === now.src;
    var a = words(was.text), b = words(now.text), shared = 0;
    a.forEach(function (w) { if (b.indexOf(w) >= 0) shared++; });
    return shared / (a.length + b.length - shared) >= 0.75;
  };
  var guards = [], seen = null;
  var mark = function (el, key, on) {
    var list = (el.getAttribute('data-office-veiled') || '').split(' ').filter(function (k) { return k && k !== key; });
    if (on) list.push(key);
    if (list.length) el.setAttribute('data-office-veiled', list.join(' '));
    else el.removeAttribute('data-office-veiled');
  };
  var pass = function () {
    guards.forEach(function (g) {
      var found = [];
      try {
        found = Array.prototype.filter.call(document.querySelectorAll(g.s), function (el) { return alike(el, g.p); });
      } catch (e) {}
      // Not at its place: word for word, and the only one, among its kind.
      var said = parts(g.p).text;
      if (!found.length && g.f && said.length >= 4) {
        try {
          var kin = document.querySelectorAll(g.f);
          for (var i = 0; i < kin.length && i < 1000; i++) {
            if (window.__officePrint(kin[i]) === g.p) found.push(kin[i]);
          }
        } catch (e) {}
      }
      if (found.length !== 1) found = [];
      document.querySelectorAll('[data-office-veiled~="' + g.k + '"]').forEach(function (el) {
        if (found.indexOf(el) < 0) mark(el, g.k, false);
      });
      found.forEach(function (el) { mark(el, g.k, true); });
    });
  };
  // The things to check, read from the comments in the site's sheet.
  window.__officeGuard = function (css) {
    guards = [];
    var re = /\/\*office-guard (.*?)\*\//g, m;
    while ((m = re.exec(css))) {
      try { guards.push(JSON.parse(m[1])); } catch (e) {}
    }
    if (guards.length && !seen) {
      seen = new MutationObserver(function () { if (guards.length) pass(); });
      seen.observe(document, { childList: true, subtree: true, characterData: true,
                               attributes: true, attributeFilter: ['src', 'class', 'id'] });
    }
    pass();
  };
})();
