/* The sheet over the Bots pages: the focus starts in it, stays in it, and goes back to
   the link that opened it. Opening and closing load a page, so the link's address is
   kept in between. */
(function () {
  var key = 'loopx-bot-opener';
  var sheet = document.querySelector('.bot-sheet');
  if (!sheet) {
    var opener = sessionStorage.getItem(key);
    sessionStorage.removeItem(key);
    if (!opener) return;
    var links = Array.from(document.querySelectorAll('.bot-page a')).concat(Array.from(document.querySelectorAll('.pane-list a')));
    var link = links.find(function (a) { return a.getAttribute('href') === opener && a.getClientRects().length; });
    if (link) link.focus({ preventScroll: true });
    return;
  }

  var back = sheet.getAttribute('data-back');
  function closing() { sessionStorage.setItem(key, sheet.getAttribute('data-opener')); }
  sessionStorage.removeItem(key);
  document.querySelectorAll('.ny-sheet-close, .ny-sheet-backdrop').forEach(function (a) {
    a.addEventListener('click', closing);
  });

  // A routine is saved once: a second click must not find its card used up. The first
  // one is sent with its button, which is why that is disabled only after it.
  var form = sheet.querySelector('.auto-form');
  if (form) {
    var sent = false;
    var disable = function (off) {
      form.querySelectorAll('[type="submit"]').forEach(function (b) { b.disabled = off; });
    };
    form.addEventListener('submit', function (e) {
      if (sent) { e.preventDefault(); return; }
      sent = true;
      setTimeout(function () { disable(true); });
    });
    // The browser's Back shows the page as it was left.
    window.addEventListener('pageshow', function (e) {
      if (!e.persisted) return;
      sent = false;
      disable(false);
    });
  }

  function stops() {
    var all = sheet.querySelectorAll('a[href], button, input, textarea, select, summary');
    return Array.prototype.filter.call(all, function (n) {
      return !n.disabled && n.type !== 'hidden' && n.tabIndex >= 0 && n.getClientRects().length > 0;
    });
  }

  document.addEventListener('keydown', function (e) {
    // The confirm dialog is on top and has its own keys.
    if (e.defaultPrevented || document.querySelector('dialog[open]')) return;
    // While an input method composes, its keys are not for the page.
    if (e.isComposing || e.keyCode === 229) return;
    if (e.key === 'Escape') {
      closing();
      location.href = back;
    } else if (e.key === 'Tab') {
      var all = stops();
      var at = document.activeElement;
      var first = all[0], last = all[all.length - 1];
      var to = null;
      if (!sheet.contains(at)) to = e.shiftKey ? last : first;
      else if (e.shiftKey && (at === first || at === sheet)) to = last;
      else if (!e.shiftKey && at === last) to = first;
      if (to) { e.preventDefault(); to.focus(); }
    }
  });

  // A form to fill in starts at its first empty box, what is already there at the top.
  var name = sheet.querySelector('#bot-name');
  var failed = sheet.querySelector('.bot-memory[open] textarea');
  (failed || (name && !name.value ? name : sheet)).focus({ preventScroll: !failed });
})();
