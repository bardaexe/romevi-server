// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

// What the player does shows with the game's next frames. The engine draws a page that changes in its
// animation frames with every frame the game presents, and any other 50 times a second at most, 20 ms
// or more after the change. So for a moment after the pointer moves or a button or a key is pressed, a
// clear pixel over the page changes its colour, which nobody sees and no layout waits for. Not while the
// wheel scrolls: each step of that comes with the game's frames as it is and only moves what is laid
// out, while a change of colour has the whole page put together anew, which for a long list costs much.
(function () {
  // The wheel's scrolling is on its way (below).
  var scrolls = false;

  // How long it goes on after the last move and any other input, in milliseconds.
  var MOVED = 80, MOMENT = 250;
  var until = 0, runs = false, odd = false, pixel = null;
  function step(now) {
    runs = now < until && !scrolls && !!document.documentElement;
    if (!runs) {
      if (pixel) pixel.remove();
      return;
    }
    if (!pixel) {
      pixel = document.createElement('div');
      pixel.style.cssText = 'all: initial; position: fixed; left: 0; top: 0; width: 1px; height: 1px; pointer-events: none';
    }
    if (!pixel.isConnected) document.documentElement.appendChild(pixel);
    odd = !odd;
    pixel.style.backgroundColor = odd ? 'rgba(1, 1, 1, 0)' : 'rgba(2, 2, 2, 0)';
    requestAnimationFrame(step);
  }
  ['mousemove', 'mousedown', 'mouseup', 'keydown', 'keyup'].forEach(function (type) {
    EventTarget.prototype.addEventListener.call(window, type, function () {
      until = Math.max(until, performance.now() + (type === 'mousemove' ? MOVED : MOMENT));
      if (runs || scrolls) return;
      runs = true;
      requestAnimationFrame(step);
    }, { capture: true, passive: true });
  });

  // The wheel scrolls smoothly, as in every browser: the engine moves a page a whole notch in one
  // step. The page hears its wheel events as they are and may take them (`preventDefault`); what it
  // leaves is scrolled here, over a few frames.
  // The part of the way left after each millisecond, and the way under which it is done, in pixels.
  var KEPT = Math.exp(-1 / 45), DONE = 0.5;
  // What scrolls now: the element, how far it is still to go, and where it was last put.
  var goes = null, way = 0, at = 0, before = 0;

  function rolls(element, delta) {
    var root = element === (document.scrollingElement || document.documentElement);
    var style = getComputedStyle(element).overflowY;
    if (root ? style === 'hidden' : style !== 'auto' && style !== 'scroll') return false;
    var most = element.scrollHeight - element.clientHeight;
    if (most < 1) return false;
    return delta < 0 ? element.scrollTop > 0 : element.scrollTop < most - 0.5;
  }

  function found(target, delta) {
    for (var node = target; node; node = node.parentNode || node.host) {
      if (node.nodeType === 1 && rolls(node, delta)) return node;
    }
    return null;
  }

  function scroll(now) {
    var gone = Math.min(Math.max(now - before, 0), 50);
    before = now;
    // Something else moved it, or it left the page: it is theirs.
    if (!goes || !goes.isConnected || Math.abs(goes.scrollTop - at) > 1.5) {
      goes = null;
      scrolls = false;
      return;
    }
    var left = way * Math.pow(KEPT, gone);
    if (Math.abs(left) < DONE) left = 0;
    var wanted = at + way - left;
    goes.scrollTop = wanted;
    var got = goes.scrollTop;
    // At its end, or an engine that takes whole pixels: what it did not take stays to be done.
    var stuck = Math.abs(got - wanted) > 1;
    way = stuck ? 0 : left + (wanted - got);
    at = got;
    if (left === 0 || stuck) {
      goes = null;
      scrolls = false;
      return;
    }
    requestAnimationFrame(scroll);
  }

  // The last to hear it: the page's own listeners come first.
  EventTarget.prototype.addEventListener.call(window, 'wheel', function (event) {
    if (event.defaultPrevented || event.deltaMode !== 0 || event.ctrlKey || !event.deltaY) return;
    var target = event.composedPath ? event.composedPath()[0] : event.target;
    var element = found(target, event.deltaY);
    if (!element) return;
    event.preventDefault();
    if (element !== goes || way * event.deltaY < 0) {
      goes = element;
      way = 0;
      at = element.scrollTop;
    }
    way += event.deltaY;
    if (scrolls) return;
    scrolls = true;
    before = performance.now();
    requestAnimationFrame(scroll);
  }, { passive: false });
})();
