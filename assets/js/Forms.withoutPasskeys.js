(function () {
  var real = window.PublicKeyCredential;
  if (!real) return;
  var claimed = false;
  function answered() {
    if (claimed) return true;
    try {
      if (navigator.credentials && Object.getOwnPropertyDescriptor(navigator.credentials, 'get')) claimed = true;
      else if ((new Error().stack || '').indexOf('-extension://') >= 0) claimed = true;
    } catch (e) {}
    return claimed;
  }
  function refused() { return new DOMException('The operation either timed out or was not allowed.', 'NotAllowedError'); }
  // Methods, not arrow functions: their names and lengths are WebKit's.
  var none = {
    isConditionalMediationAvailable() { return Promise.resolve(false); },
    isUserVerifyingPlatformAuthenticatorAvailable() { return Promise.resolve(false); },
    getClientCapabilities() {
      var native = none.native.getClientCapabilities;
      return Promise.resolve(native ? native.call(real) : {}).then(function (caps) {
        var told = {};
        Object.keys(caps || {}).forEach(function (key) { told[key] = caps[key]; });
        ['conditionalCreate', 'conditionalGet', 'hybridTransport', 'passkeyPlatformAuthenticator',
         'userVerifyingPlatformAuthenticator'].forEach(function (key) { told[key] = false; });
        return told;
      });
    },
    native: {}
  };
  ['isConditionalMediationAvailable', 'isUserVerifyingPlatformAuthenticatorAvailable', 'getClientCapabilities'].forEach(function (name) {
    var native = real[name];
    if (typeof native !== 'function') return;
    none.native[name] = native;
    var ours = none[name];
    var wrapped = { [name]() { return answered() ? native.apply(this, arguments) : ours.apply(this, arguments); } }[name];
    try { Object.defineProperty(real, name, { configurable: true, writable: true, enumerable: true, value: wrapped }); } catch (e) {}
  });
  var proto = CredentialsContainer.prototype;
  // Search's own handling, if it stands ahead of this: then `native` is it.
  var relayed = !!proto[Symbol.for('search.passkeys')];
  function forKey(name, options) {
    var pk = options.publicKey;
    if (name === 'create') return !!(pk.authenticatorSelection && pk.authenticatorSelection.authenticatorAttachment === 'cross-platform');
    if (options.mediation === 'conditional') return false;
    return Array.prototype.some.call(pk.allowCredentials || [], function (c) {
      return Array.prototype.some.call((c && c.transports) || [], function (t) { return t === 'usb' || t === 'nfc' || t === 'ble'; });
    });
  }
  ['get', 'create'].forEach(function (name) {
    var native = proto[name];
    try {
      Object.defineProperty(proto, name, {
        configurable: true, writable: true,
        value: { [name](options) {
          if (!options || !options.publicKey) return native.apply(this, arguments);
          var signal = options.signal;
          if (signal && signal.aborted) return Promise.reject(signal.reason || new DOMException('The operation was aborted.', 'AbortError'));
          try { if (relayed && forKey(name, options)) return native.apply(this, arguments); } catch (e) {}
          return Promise.reject(refused());
        } }[name]
      });
    } catch (e) {}
  });
})();
