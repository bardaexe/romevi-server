// ROME VI NUI bridge: put at the top of every page of a resource.
// The page talks to its resource's server script the way a FiveM page talks to its client
// script: fetch('https://<resource>/<callback>', { method: 'POST', body: JSON.stringify(data) }).
(function () {
  var resource = __RESOURCE__, token = __TOKEN__;
  window.GetParentResourceName = function () { return resource; };
  window.invokeNative = window.invokeNative || function () {};
  // https://<resource>/<name> and FiveM's https://cfx-nui-<resource>/<name> are callbacks;
  // nui://<resource>/<file> is a file of the page.
  function route(url) {
    try {
      var parsed = new URL(String(url), location.href);
      var host = parsed.hostname.toLowerCase();
      if (parsed.protocol === 'nui:' && host === resource) return { url: parsed.pathname + parsed.search };
      if ((parsed.protocol === 'https:' || parsed.protocol === 'http:') &&
          (host === resource || host === 'cfx-nui-' + resource)) {
        return { url: '/__nui/callback' + parsed.pathname, callback: true };
      }
    } catch (error) {}
    return null;
  }
  var realFetch = window.fetch;
  if (realFetch) {
    window.fetch = function (input, init) {
      var url = typeof input === 'string' || input instanceof URL ? input : input && input.url;
      var routed = route(url);
      if (!routed) return realFetch.call(this, input, init);
      init = Object.assign({}, init || {});
      if (routed.callback) {
        var headers = new Headers(init.headers || (typeof input === 'object' && input.headers) || {});
        headers.set('X-Nui-Token', token);
        init.headers = headers;
        init.method = init.method || 'POST';
        if (init.body === undefined && typeof input === 'object' && !(input instanceof URL)) {
          return input.clone().text().then(function (body) {
            init.body = body;
            return realFetch.call(window, routed.url, init);
          });
        }
      }
      return realFetch.call(this, routed.url, init);
    };
  }
  var open = XMLHttpRequest.prototype.open, send = XMLHttpRequest.prototype.send;
  XMLHttpRequest.prototype.open = function (method, url) {
    var routed = route(url), args = Array.prototype.slice.call(arguments);
    this.__nuiCallback = !!(routed && routed.callback);
    if (routed) args[1] = routed.url;
    return open.apply(this, args);
  };
  XMLHttpRequest.prototype.send = function () {
    if (this.__nuiCallback) this.setRequestHeader('X-Nui-Token', token);
    return send.apply(this, arguments);
  };
})();
