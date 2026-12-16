(() => {
  const Script = window.HTMLScriptElement;
  const d = Script && Object.getOwnPropertyDescriptor(Script.prototype, "src");
  if (!d || !d.get || !d.configurable) return;
  const apply = Reflect.apply, read = d.get, Ask = Event, target = EventTarget.prototype;
  const dispatch = target.dispatchEvent, listen = target.addEventListener, unlisten = target.removeEventListener;
  const prefix = String.prototype.startsWith;
  const getter = Object.getOwnPropertyDescriptor({
    get src() {
      const value = apply(read, this, []);
      if (typeof value !== "string" || !apply(prefix, value, ["webkit-masked-url:"])) return value;
      let address = null;
      const hear = (event) => { if (typeof event.detail === "string") address = event.detail; };
      apply(listen, this, ["search-extension-address-is", hear]);
      try { apply(dispatch, this, [new Ask("search-extension-address")]); } catch (e) {}
      apply(unlisten, this, ["search-extension-address-is", hear]);
      return address || value;
    },
  }, "src").get;
  Object.defineProperty(Script.prototype, "src", { configurable: true, enumerable: d.enumerable, get: getter, set: d.set });
})();
