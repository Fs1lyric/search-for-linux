(() => {
  if (globalThis.__officeDrafts) return;
  const fields = new Set();
  let registered = false;
  function eligible(el) {
    return el instanceof HTMLTextAreaElement || el.isContentEditable ||
      (el instanceof HTMLInputElement && ['text','email','url','tel','number'].includes(el.type));
  }
  function register() {
    if (registered || !fields.size) return;
    registered = true;
    window.webkit.messageHandlers.officeDrafts.postMessage(true);
  }
  document.addEventListener('input', event => {
    const el = event.target;
    if (!event.isTrusted || !el || fields.has(el)) return;
    if (!eligible(el)) return;
    for (const old of fields) if (!old.isConnected) fields.delete(old);
    fields.add(el);
    register();
  }, true);
  globalThis.__officeDrafts = () => {
    for (const el of fields) {
      if (!el.isConnected || !eligible(el)) continue;
      if (el.isContentEditable ? el.textContent.trim() :
          el.value.trim() && el.value !== el.defaultValue) return true;
    }
    fields.clear();
    registered = false;
    return false;
  };
  window.addEventListener('pageshow', event => {
    if (event.persisted) { registered = false; register(); }
  });
})();
