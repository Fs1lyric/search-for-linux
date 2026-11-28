(() => {
  if (location.origin + location.pathname + location.search !== {{quoted}}) throw "{{movedMarker}}";
  let element = null;
  const take = (event) => { element = event.target; };
  document.addEventListener("{{name}}", take, true);
  document.dispatchEvent(new Event("{{name}}-ask"));
  document.removeEventListener("{{name}}", take, true);
  const saved = Object.getOwnPropertyDescriptor(document, "currentScript");
  queueMicrotask(() => {
    try { if (saved) Object.defineProperty(document, "currentScript", saved); else delete document.currentScript; } catch (e) {}
  });
  if (element instanceof HTMLScriptElement && element.isConnected) {
    try { Object.defineProperty(document, "currentScript", { configurable: true, get: () => element }); } catch (e) {}
  }
})();
