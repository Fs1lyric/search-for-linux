(() => {
  const root = globalThis;
  if (root.__searchStorageGuard || typeof root.Storage !== "function") return;
  try { Object.defineProperty(root, "__searchStorageGuard", { value: true }); } catch (e) { return; }
  const Storage = root.Storage, define = Object.defineProperty, defineAll = Object.defineProperties, reflect = Reflect.defineProperty;
  const own = Object.prototype.hasOwnProperty;
  // undefined: not a define this guard touches; false: refused; else the
  // descriptor to hand WebKit.
  const mend = (target, key, desc) => {
    if (typeof key === "symbol" || !desc || typeof desc !== "object") return undefined;
    let storage = false;
    try { storage = target instanceof Storage; } catch (e) {}
    if (!storage) return undefined;
    if (own.call(desc, "get") || own.call(desc, "set")) return false;
    if (own.call(desc, "value")) return undefined;
    if (!own.call(desc, "writable")) return false;
    return { ...desc, value: undefined };
  };
  const refused = (key) => new TypeError("Cannot define property " + String(key) + " on Storage");
  define(Object, "defineProperty", { configurable: true, writable: true, value: {
    defineProperty(target, key, desc) {
      const m = mend(target, key, desc);
      if (m === false) throw refused(key);
      return define(target, key, m || desc);
    } }.defineProperty });
  define(Reflect, "defineProperty", { configurable: true, writable: true, value: {
    defineProperty(target, key, desc) {
      const m = mend(target, key, desc);
      if (m === false) return false;
      return reflect(target, key, m || desc);
    } }.defineProperty });
  define(Object, "defineProperties", { configurable: true, writable: true, value: {
    defineProperties(target, props) {
      let storage = false;
      try { storage = target instanceof Storage; } catch (e) {}
      if (!storage || !props || typeof props !== "object") return defineAll(target, props);
      for (const key of Reflect.ownKeys(props)) {
        if (!Object.prototype.propertyIsEnumerable.call(props, key)) continue;
        const desc = props[key];
        const m = mend(target, key, desc);
        if (m === false) throw refused(key);
        define(target, key, m || desc);
      }
      return target;
    } }.defineProperties });
})();
