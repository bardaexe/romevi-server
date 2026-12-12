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
// Sound and video in this engine (Servo with GStreamer): an element that has played to its end
// does not play again, and an MP3 that reaches its end with `loop` set ends the page host. So
// `loop` is done here, by starting the element again when it ends, and play() after the end
// loads the element afresh first.
(function () {
  if (!window.HTMLMediaElement) return;
  var media = HTMLMediaElement.prototype, play = media.play, load = media.load;
  var attribute = Element.prototype.removeAttribute;
  // Sound does not outlive its page: when the page goes (its resource stopped), its WebAudio
  // is closed and its media stopped, whether in the page or not.
  var playing = [], contexts = [];
  ['AudioContext', 'webkitAudioContext'].forEach(function (name) {
    var Real = window[name];
    if (typeof Real !== 'function') return;
    window[name] = class extends Real {
      constructor() { super(...arguments); contexts.push(this); }
    };
  });
  function silence() {
    contexts.forEach(function (context) { try { context.close(); } catch (error) {} });
    playing.forEach(function (element) {
      try { element.pause(); element.removeAttribute('src'); load.call(element); } catch (error) {}
    });
  }
  window.addEventListener('message', function (event) {
    if (event.source === window.parent && event.data && event.data.__nui === 'stop') {
      event.stopImmediatePropagation();
      silence();
    }
  });
  window.addEventListener('pagehide', silence);
  function ended(event) {
    var element = event.target;
    element.__nuiEnded = true;
    if (element.__nuiLoop) element.play();
  }
  function watch(element) {
    if (element.__nuiWatched) return;
    element.__nuiWatched = true;
    playing.push(element);
    element.addEventListener('ended', ended);
    if (element.hasAttribute('loop')) {
      element.__nuiLoop = true;
      attribute.call(element, 'loop');
    }
  }
  Object.defineProperty(media, 'loop', {
    configurable: true,
    enumerable: true,
    get: function () { return !!this.__nuiLoop; },
    set: function (value) { watch(this); this.__nuiLoop = !!value; },
  });
  media.play = function () {
    watch(this);
    if (this.__nuiEnded) {
      this.__nuiEnded = false;
      load.call(this);
    }
    return play.apply(this, arguments);
  };
  // <audio loop> and <video loop> in the markup, before they can play.
  function scan(node) {
    if (node instanceof HTMLMediaElement) watch(node);
    if (node.querySelectorAll) Array.prototype.forEach.call(node.querySelectorAll('audio, video'), watch);
  }
  new MutationObserver(function (changes) {
    changes.forEach(function (change) {
      if (change.type === 'attributes') {
        if (change.target instanceof HTMLMediaElement && change.target.hasAttribute('loop')) {
          change.target.__nuiWatched = false;
          watch(change.target);
        }
      } else {
        Array.prototype.forEach.call(change.addedNodes, scan);
      }
    });
  }).observe(document, { childList: true, subtree: true, attributes: true, attributeFilter: ['loop'] });
})();
