(() => {
  const w = window.__searchWatch || (window.__searchWatch = { n: 1, seen: 0 });
  if (!w.mo) {
    const bump = () => { w.n++; };
    w.mo = new MutationObserver(bump);
    w.mo.observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
    try {
      w.ro = new ResizeObserver(bump);
      w.ro.observe(document.documentElement);
      if (document.body) w.ro.observe(document.body);
    } catch (e) {}
    addEventListener("load", bump, true);
    try { document.fonts.addEventListener("loadingdone", bump); } catch (e) {}
  }
  if (w.ro && document.body && w.body !== document.body) { w.body = document.body; w.ro.observe(document.body); }
  if (!{{force}} && w.seen === w.n) return null;
  w.seen = w.n;
  const size = ({{preferred}})();
  w.mo.takeRecords();
  return size;
})()
