// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// ROME VI NUI bridge: put at the top of every page of a resource.
// The page talks to its resource's server script with `Nui.call(name, data)`. The call goes to
// the page's own address with its secret; its body travels in a header, which the host reads
// (it sees a request's address and headers, not its body).
// What the page writes to its console is marked with its resource and the place of the call, for the
// log (`src/console.rs`): the engine says neither.
(function () {
  var name = __RESOURCE__, MARK = '\u0001', PERCENT = '\u0002';
  // All of them, whatever the log shows: a page must not find out what the player switched on.
  ['debug', 'log', 'info', 'warn', 'error'].forEach(function (level) {
    var real = console[level];
    if (typeof real !== 'function') return;
    console[level] = function () {
      var said = Array.prototype.slice.call(arguments), at = '';
      try { at = (String(new Error().stack).split('\n')[1] || '').replace(/%/g, PERCENT); } catch (error) {}
      var mark = MARK + name + MARK + at + MARK;
      if (typeof said[0] === 'string') said[0] = mark + said[0];
      else said.unshift(mark);
      return real.apply(console, said);
    };
  });
})();
(function () {
  // `dui`: the number of the page drawn into the world this is (its DUI), or null over the screen.
  var resource = __RESOURCE__, token = __TOKEN__, dui = __DUI__;
  // The holder asks every page, every second, whether it still answers: a page whose script
  // never returns does not, and is ended.
  window.addEventListener('message', function (event) {
    if (event.source === window.parent && event.data && event.data.__nui === 'ping') {
      event.stopImmediatePropagation();
      window.parent.postMessage({ __nui: 'pong' }, '*');
    }
  });
  // The page is given the keyboard, or gives it back. What it has focused stays focused: a page is
  // often told to open its line before it is given the keys. How many keys came, and how many of
  // them in a text field, is counted from one to the other and told: never which.
  var keys = 0, field = 0, given = 0, lost = null;
  // How long after it was given them the page takes the keyboard again if it loses it, in
  // milliseconds: what was given back a moment before may only arrive now.
  var SETTLES = 1000;
  // `at`: what is to have the keys, if the page has nothing focused.
  function take(at) {
    if (!document.hasFocus()) window.focus();
    if (at && at !== document.body && at !== document.activeElement) at.focus();
  }
  window.addEventListener('blur', function (event) {
    if (!given || Date.now() - given > SETTLES) return;
    if (event.target !== window) {
      lost = event.target;
      setTimeout(function () { lost = null; });
      return;
    }
    var at = lost, active = document.activeElement;
    if (active && active.nodeName === 'IFRAME') return;
    setTimeout(function () { if (given && !document.hasFocus()) take(at); });
  }, true);
  window.addEventListener('keydown', function (event) {
    if (!event.isTrusted) return;
    var at = event.target, name = at && at.nodeName;
    keys += 1;
    if (name === 'INPUT' || name === 'TEXTAREA' || (at && at.isContentEditable)) field += 1;
  }, true);
  window.addEventListener('message', function (event) {
    var said = event.source === window.parent && event.data && event.data.__nui;
    if (said === 'focus') {
      event.stopImmediatePropagation();
      keys = field = 0;
      given = Date.now();
      take(document.activeElement);
    } else if (said === 'unfocus') {
      event.stopImmediatePropagation();
      given = 0;
      window.parent.postMessage({ __nui: 'keys', keys: keys, field: field }, '*');
    }
  });
  // The page's object `Nui`: its resource's name, its DUI's number (null over the screen), calls
  // to the resource's server callbacks (`Nui.OnCallback` in Lua) and the messages the resource
  // sends (`Nui.Send`, `dui:Send`, `app:Send`), and in an app of the game's phone `phone` (else
  // null).
  var realFetch = window.fetch, listeners = [];
  window.addEventListener('message', function (event) {
    if (event.source !== window.parent || !listeners.length) return;
    var data = event.data;
    // The holder's own messages (ping, stop) are not the resource's.
    if (data && typeof data === 'object' && typeof data.__nui === 'string') return;
    listeners.slice().forEach(function (fn) {
      try { fn(data); } catch (error) { setTimeout(function () { throw error; }); }
    });
  });
  function call(name, data) {
    if (typeof name !== 'string' || !/^[A-Za-z0-9_.:\/-]{1,64}$/.test(name)) {
      return Promise.reject(new TypeError('Nui.call(name, data): name is 1 to 64 letters, digits, _ - . : or /'));
    }
    var headers = new Headers({ 'Content-Type': 'application/json', 'X-Nui-Token': token });
    headers.set('X-Nui-Body', encodeURIComponent(JSON.stringify(data === undefined ? null : data)));
    return realFetch.call(window, '/__nui/callback/' + name, {
      method: 'POST',
      headers: headers,
    }).then(function (response) {
      return response.text().then(function (text) {
        var value = null;
        if (text) {
          try { value = JSON.parse(text); } catch (error) { value = text; }
        }
        if (!response.ok) {
          var why = value && typeof value === 'object' && value.error ? value.error : 'status ' + response.status;
          var failed = new Error("Nui.call('" + name + "'): " + why);
          failed.status = response.status;
          throw failed;
        }
        return value;
      });
    });
  }
  // What the resource said before the page listened waits in the holder; the page is ready
  // for it once its own code first listens for messages, however it does, and the page has
  // loaded and drawn itself twice since: a page's parts often listen only once they are made
  // (after its script first ran, and after the load), each part on its own.
  var told = false;
  function ready() {
    if (told) return;
    told = true;
    function drawn() {
      requestAnimationFrame(function () {
        requestAnimationFrame(function () {
          setTimeout(function () { window.parent.postMessage({ __nui: 'ready' }, '*'); }, 50);
        });
      });
    }
    if (document.readyState === 'complete') drawn();
    else listen.call(window, 'load', drawn);
  }
  var listen = window.addEventListener;
  window.addEventListener = function (type) {
    if (type === 'message') ready();
    return listen.apply(this, arguments);
  };
  var handler = Object.getOwnPropertyDescriptor(window, 'onmessage') ||
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(window), 'onmessage');
  if (handler && handler.set && handler.configurable !== false) {
    Object.defineProperty(window, 'onmessage', {
      configurable: true,
      enumerable: true,
      get: function () { return handler.get.call(window); },
      set: function (fn) { if (fn) ready(); handler.set.call(window, fn); },
    });
  }
  function onMessage(fn) {
    if (typeof fn !== 'function') throw new TypeError('Nui.onMessage(fn): fn is a function');
    listeners.push(fn);
    ready();
  }
  // An app's page in the game's phone (`PHONE_VIEW` in ipc.rs). The phone's buttons come as presses:
  // each is a keydown and a keyup of the arrow, Enter or Escape where the focus is, and what the
  // page does not prevent the bridge does: the arrows move the focus, accept clicks, back leaves a
  // text field and else the app. The framework goes home by itself when a page does not answer.
  var phone = null;
  if (dui === 4294967295) {
    dui = null;
    phone = (function () {
      var KEYS = { up: 'ArrowUp', down: 'ArrowDown', left: 'ArrowLeft', right: 'ArrowRight', accept: 'Enter', back: 'Escape' };
      var REACH = 'a[href], button, input, select, textarea, summary, [tabindex], [contenteditable]';
      // How far the page scrolls when nothing lies that way, in pixels, and how much more a step
      // aside counts than one ahead.
      var SCROLL = 160, ASIDE = 2;
      var typing = false, checking = null;
      // The framework's own answers matter to nobody here.
      function tell(name, data) { call('phone:' + name, data).catch(function () {}); }
      function editable(at) {
        if (!at || at.disabled || at.readOnly) return false;
        if (at.nodeName === 'TEXTAREA' || at.isContentEditable) return true;
        return at.nodeName === 'INPUT' &&
          !/^(button|checkbox|color|file|image|radio|range|reset|submit)$/.test(at.type);
      }
      // A text field that has the focus is given the keyboard, and lets go of it with the focus.
      function check() {
        clearTimeout(checking);
        checking = setTimeout(function () {
          var now = editable(document.activeElement);
          if (now === typing) return;
          typing = now;
          tell('typing', { on: now });
        }, 50);
      }
      document.addEventListener('focusin', check, true);
      document.addEventListener('focusout', check, true);
      function reachable() {
        return Array.prototype.filter.call(document.querySelectorAll(REACH), function (at) {
          var box = at.getBoundingClientRect();
          return !at.disabled && at.tabIndex >= 0 && box.width > 0 && box.height > 0;
        });
      }
      function move(key) {
        var from = document.activeElement, list = reachable();
        var upright = key === 'up' || key === 'down', ahead = key === 'down' || key === 'right' ? 1 : -1;
        if (list.indexOf(from) < 0) {
          if (list.length) show(list[0]);
          else if (upright) window.scrollBy(0, SCROLL * ahead);
          return;
        }
        var here = from.getBoundingClientRect(), best = null, least = Infinity;
        function middle(box) {
          return { x: box.left + box.width / 2, y: box.top + box.height / 2 };
        }
        var start = middle(here);
        list.forEach(function (at) {
          if (at === from) return;
          var to = middle(at.getBoundingClientRect());
          var way = (upright ? to.y - start.y : to.x - start.x) * ahead;
          var aside = Math.abs(upright ? to.x - start.x : to.y - start.y);
          if (way < 1) return;
          if (way + aside * ASIDE < least) {
            least = way + aside * ASIDE;
            best = at;
          }
        });
        if (best) show(best);
        else if (upright) window.scrollBy(0, SCROLL * ahead);
      }
      function show(at) {
        at.focus();
        try { at.scrollIntoView({ block: 'nearest' }); } catch (error) {}
      }
      function press(key) {
        var name = KEYS[key], at = document.activeElement || document.body;
        if (!name || !at) return;
        function event(type) {
          return new KeyboardEvent(type, { key: name, code: name, bubbles: true, cancelable: true });
        }
        var free = at.dispatchEvent(event('keydown'));
        at.dispatchEvent(event('keyup'));
        if (key === 'back') {
          if (free && editable(at)) at.blur();
          else if (free) return tell('home');
          return tell('stay');
        }
        if (!free) return;
        if (key === 'accept') {
          if (at !== document.body && !editable(at)) at.click();
          else if (editable(at)) check();
        } else {
          move(key);
        }
      }
      // Not through window.addEventListener, which tells the holder that the page listens.
      listen.call(window, 'message', function (event) {
        if (event.source !== window.parent || !event.data || event.data.__nui !== 'press') return;
        event.stopImmediatePropagation();
        press(event.data.key);
      });
      return Object.freeze({
        // Leave the app for the phone's home screen.
        home: function () { tell('home'); },
        // The page is given the keyboard, and with `cursor` the mouse, or gives them back.
        setFocus: function (focus, cursor) { tell('focus', { focus: !!focus, cursor: !!cursor }); },
      });
    })();
  }
  // Writable and configurable, so that a page with a `Nui` of its own still loads.
  Object.defineProperty(window, 'Nui', {
    value: Object.freeze({ resource: resource, dui: dui, phone: phone, call: call, onMessage: onMessage }),
    enumerable: true,
    writable: true,
    configurable: true,
  });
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
  // Not through window.addEventListener: that tells the holder the page listens (above).
  EventTarget.prototype.addEventListener.call(window, 'message', function (event) {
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
