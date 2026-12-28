/* A Bot's conversation. The server draws every stored message; this script sends,
   streams the reply under way as plain text, and asks for the messages again when
   something changed: after each action, when a reply ends, and every 5 s while the
   page is visible (a routine's result, a reply started elsewhere). */
(function () {
  var root = document.querySelector('[data-bot]');
  if (!root) return;
  var url = root.getAttribute('data-bot');
  var words = JSON.parse(root.getAttribute('data-words'));
  var thread = root.querySelector('[data-bot-thread]');
  var live = root.querySelector('[data-bot-live]');
  var said = live.querySelector('.bot-said');
  var stream = live.querySelector('[data-bot-stream]');
  var status = live.querySelector('[data-bot-status]');
  var composer = root.querySelector('[data-bot-composer]');
  var box = composer.querySelector('textarea');
  var send = composer.querySelector('[type="submit"]');
  var stop = composer.querySelector('[data-bot-stop]');
  var model = composer.querySelector('[data-bot-model]');
  var note = root.querySelector('[data-bot-note]');
  var files = window.loopxBotFiles(composer);
  var picked = model.value; // as the server has it
  var picking = false;
  var scroller = document.querySelector('.main-scroll') || document.scrollingElement;
  var draftKey = 'loopx-bot-draft:' + url;
  var source = null; // the stream of the reply under way
  var sending = false;
  var acting = 0; // answers to cards and memories on their way
  var busy = false;
  var asked = 0; // only the answer to the newest question is drawn
  var shown = thread.firstElementChild; // the messages on the page
  var drawn = shown.innerHTML; // as the server sent them
  var latest = shown; // the server's last answer, drawn or not
  var told = ''; // the time last sent as read

  if (window.__loopToolLabels) {
    window.__loopToolLabels['memory.save'] = words.remember;
    window.__loopToolLabels['memory.forget'] = words.forget;
    window.__loopToolLabels['routine.propose'] = words.propose;
  }

  function post(path, fields) {
    var body = new URLSearchParams(fields);
    if (!body.has('csrf_token')) body.set('csrf_token', composer.elements.csrf_token.value);
    return fetch(url + path, { method: 'POST', body: body, headers: { 'X-Requested-With': 'fetch' } })
      .then(function (r) {
        return r.json().then(function (v) {
          if (r.ok) return v;
          var error = new Error(v.error || words.failed);
          error.answer = v;
          throw error;
        }, function () { throw new Error(words.failed); });
      }, function () { throw new Error(words.failed); });
  }
  function toast(error) { if (window.loopxToast) window.loopxToast(error.message, false); }

  // Whoever is at the end stays there as the conversation grows; whoever scrolled up
  // stays where they are.
  var atEnd = true;
  function toEnd() { if (atEnd) scroller.scrollTop = scroller.scrollHeight; }
  scroller.addEventListener('scroll', function () {
    atEnd = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 80;
  });
  new ResizeObserver(toEnd).observe(root);
  window.addEventListener('load', toEnd);

  function controls() {
    send.hidden = !!source;
    stop.hidden = !source;
    send.disabled = sending || busy || picking || !files.ready() || !(box.value.trim() || files.ids().length);
    model.disabled = sending || busy || picking || !!source;
  }
  function grow() {
    box.style.height = 'auto';
    box.style.height = Math.min(box.scrollHeight, 200) + 'px';
  }

  // A selection in the thread is being read or copied: drawing would drop it.
  function selecting() {
    var picked = window.getSelection();
    return !!picked && picked.rangeCount > 0 && !picked.isCollapsed && picked.getRangeAt(0).intersectsNode(thread);
  }

  // The controls of the thread that do the same as `el`.
  function alike(el) {
    function what(n) {
      var form = n.form ? new URLSearchParams(new FormData(n.form)).toString() : '';
      return [n.tagName, n.getAttribute('href'), n.value, form, foldOf(n)].join(' ');
    }
    var mine = what(el);
    return Array.prototype.filter.call(thread.querySelectorAll('a, button, summary'), function (n) { return what(n) === mine; });
  }

  // The routine card with this id, as `where` has it.
  function cardIn(where, id) {
    return Array.prototype.find.call(where.querySelectorAll('[data-bot-card]'), function (n) {
      return n.getAttribute('data-bot-card') === id;
    });
  }

  // A card with the focus in it stays as it is even when it can no longer be
  // answered (too old, or answered elsewhere): it never goes from under the user.
  // True when `body` got the card of the page for its own.
  function keepCard(body, focus) {
    var card = focus.closest('section[data-bot-card]');
    var next = card && cardIn(body, card.getAttribute('data-bot-card'));
    if (!next || next.tagName === card.tagName) return false;
    next.replaceWith(card);
    return true;
  }

  // Which row of failures `n` opens, if it is its summary.
  function foldOf(n) { return n.tagName === 'SUMMARY' ? n.parentNode.getAttribute('data-bot-fold') : ''; }

  // Rows of failures that are open stay open.
  function keepOpen(body) {
    var open = Array.prototype.map.call(thread.querySelectorAll('[data-bot-fold][open]'), function (n) {
      return n.getAttribute('data-bot-fold');
    });
    body.querySelectorAll('[data-bot-fold]').forEach(function (n) {
      if (open.indexOf(n.getAttribute('data-bot-fold')) >= 0) n.open = true;
    });
  }

  // Puts the messages of `body` in the thread; the focus stays on the same control.
  function draw(body, polled) {
    if (body.innerHTML !== drawn) {
      var focus = document.activeElement;
      var inside = thread.contains(focus);
      var nth = inside && focus !== thread ? alike(focus).indexOf(focus) : -1;
      var same = nth < 0 ? null : focus;
      var controls = same && alike(same).length;
      drawn = body.innerHTML;
      keepOpen(body);
      // Not what the server has, so the next answer is drawn again.
      if (polled && same && keepCard(body, same)) drawn = '';
      thread.replaceChildren(body);
      if (inside) {
        var again = same ? alike(same) : [];
        // One fewer means that the control itself may be the one that is gone.
        ((again.length === controls && again[nth]) || thread).focus({ preventScroll: true });
      }
    }
    shown = body;
  }

  // Tells the server what the user can see, which clears the dots.
  function tellRead() {
    var at = shown.getAttribute('data-last');
    if (document.hidden || !shown.hasAttribute('data-unread') || at === told) return;
    told = at;
    post('/read', { at: at }).then(function (left) {
      if (left.unread) told = ''; // it did not count, so it is said again
      if (!left.unread) clearDot('.nav-list a[href="' + url + '"]');
      if (!left.any) clearDot('.nav-views a[href="/bots"]');
    }).catch(function () { told = ''; }); // the next poll tries again
  }
  function clearDot(link) {
    var dot = document.querySelector('.sidebar ' + link + ' .nav-dot');
    if (dot) dot.remove();
  }

  // What the server says about the reply: attach to it, or free the composer.
  function follow(body) {
    latest = body;
    busy = body.hasAttribute('data-busy');
    var key = body.getAttribute('data-reply-key');
    if (key && !source) attach(key);
    var state = document.querySelector('.sidebar .nav-list a[href="' + url + '"] .nav-state');
    if (state) {
      state.textContent = body.getAttribute('data-state');
      state.className = 'nav-state is-' + (busy ? 'active' : 'idle');
    }
    controls();
  }

  // `polled`: nobody waits for it, so it gives way to whatever goes on.
  function refresh(polled) {
    var mine = ++asked;
    return fetch(url + '/messages').then(function (r) {
      if (r.status === 404) { location.href = '/bots'; return null; }
      return r.ok ? r.text() : null;
    }).then(function (html) {
      if (html === null || mine !== asked) return;
      if (polled && (source || sending || acting)) return;
      var page = document.createElement('template');
      page.innerHTML = html;
      var body = page.content.firstElementChild;
      if (!body) return;
      if (!polled || !selecting()) draw(body, polled);
      follow(body);
      tellRead();
    }).catch(function () {});
  }

  function attach(key) {
    var text = '';
    // A new row of tools for each reply.
    said.querySelectorAll('.tool-chips').forEach(function (n) { n.remove(); });
    stream.textContent = '';
    live.classList.remove('is-stopping');
    status.textContent = words.thinking;
    status.parentNode.hidden = false;
    live.hidden = false;
    stop.disabled = false;
    var chips = window.__loopToolChips(said);
    var reveal = window.__loopTextReveal(function (shown) {
      stream.textContent = shown;
      status.parentNode.hidden = shown !== '' && !live.classList.contains('is-stopping');
    });
    var es = source = new EventSource('/activity/chat-stream?reply_key=' + encodeURIComponent(key));
    controls();

    function finish() {
      if (source !== es) return;
      es.close();
      refresh().then(function () {
        reveal.stop();
        source = null;
        live.hidden = true;
        // It may still run: the connection broke, not the reply.
        if (latest.hasAttribute('data-reply-key')) setTimeout(function () { if (!source) refresh(); }, 1000);
        controls();
      });
    }
    es.addEventListener('chunk', function (e) { text += JSON.parse(e.data); reveal.set(text); });
    es.addEventListener('tool', function (e) {
      var event = JSON.parse(e.data);
      // The card of a routine comes with the stored reply; the one the chips would
      // draw belongs to the main chat.
      if (event.kind !== 'pending') chips(event);
    });
    es.addEventListener('done', function (e) {
      es.close(); // or the browser would connect again
      reveal.set(JSON.parse(e.data) || text);
      reveal.finish(finish);
    });
    es.addEventListener('error', finish);
  }

  // `attached`: the ids of the files that go with it.
  function say(text, attached, from) {
    if (sending || source || busy || picking || !(text.trim() || attached.length) || (from && !files.ready())) return;
    sending = true;
    atEnd = true;
    asked++; // a poll under way knows nothing of this message
    controls();
    var fields = attached.map(function (id) { return ['file', id]; });
    post('/chat', [['text', text]].concat(fields)).then(function () {
      if (from === box) {
        box.value = '';
        files.clear();
        sessionStorage.removeItem(draftKey);
        grow();
      }
      return refresh();
    }, function (error) {
      toast(error);
      return refresh();
    }).then(function () { sending = false; controls(); });
  }

  composer.addEventListener('submit', function (e) { e.preventDefault(); say(box.value, files.ids(), box); });
  box.addEventListener('keydown', function (e) {
    if (e.key !== 'Enter' || e.shiftKey || e.isComposing || e.keyCode === 229) return;
    e.preventDefault();
    say(box.value, files.ids(), box);
  });
  box.addEventListener('input', function () {
    sessionStorage.setItem(draftKey, box.value);
    grow();
    controls();
  });
  model.addEventListener('change', function () {
    picking = true;
    controls();
    post('/model', { model: model.value }).then(function (v) {
      picked = model.value;
      note.innerHTML = v.note;
    }, function (error) {
      model.value = picked;
      toast(error);
    }).then(function () { picking = false; controls(); model.focus(); });
  });
  stop.addEventListener('click', function () {
    stop.disabled = true;
    live.classList.add('is-stopping');
    status.textContent = words.stopping;
    status.parentNode.hidden = false;
    // The stream says when it has stopped.
    post('/stop', {}).catch(function (error) { stop.disabled = false; toast(error); });
  });
  thread.addEventListener('submit', function (e) {
    var form = e.target;
    if (form.hasAttribute('data-bot-retry')) {
      e.preventDefault();
      say(form.getAttribute('data-bot-retry'), new FormData(form).getAll('file'));
    } else if (form.hasAttribute('data-bot-memory')) {
      e.preventDefault();
      act('/memory', form, e.submitter);
    } else if (form.hasAttribute('data-bot-answer')) {
      e.preventDefault();
      var id = form.closest('[data-bot-card]').getAttribute('data-bot-card');
      act('/card', form, e.submitter).then(function () {
        // What the card became, with the way on: its page, or Turn on.
        var card = document.activeElement === thread && cardIn(thread, id);
        var next = card && (card.querySelector('button') || card.querySelector('a'));
        if (next) next.focus({ preventScroll: true });
      });
    }
  });

  // Sends a form of the thread with the button that was pressed, and draws the
  // messages again.
  function act(path, form, button) {
    var fields = new FormData(form, button);
    thread.focus({ preventScroll: true }); // a disabled button cannot keep it
    disable(form, true);
    // Until the answer is drawn, no poll may put a fresh copy of the form in its place.
    acting++;
    asked++;
    return post(path, fields).then(function (v) {
      // Something the messages cannot show.
      if (v.message && window.loopxToast) window.loopxToast(v.message, true);
    }, function (error) {
      disable(form, false);
      if (document.activeElement === thread && button) button.focus({ preventScroll: true });
      toast(error);
    }).then(function () { return refresh(); }).then(function () {
      acting--;
      disable(form, false); // it is still there when the messages could not be read
    });
  }
  // The browser's Back shows the page as it was left, maybe with an answer on its way.
  window.addEventListener('pageshow', function (e) {
    if (!e.persisted) return;
    thread.querySelectorAll('form').forEach(function (f) { disable(f, false); });
    refresh();
  });
  // Opening a row of failures shows its first ones, not the end of the page.
  thread.addEventListener('click', function (e) {
    if (e.target.closest('.bot-earlier > summary')) atEnd = false;
  });

  function disable(form, off) {
    form.querySelectorAll('button').forEach(function (b) { b.disabled = off; });
  }

  // Settings: a change to the memory draws that section again and nothing else, so
  // what is typed in the form above it, or in another memory, stays.
  var sheet = document.querySelector('.bot-sheet');
  function memories() { return sheet && sheet.querySelector('[data-bot-memories]'); }

  // What the server has of a box. Not its defaultValue: after an error that is the
  // text that could not be saved.
  function stored(box) {
    var edit = box.closest('details');
    return edit ? edit.querySelector('.bot-memory-line').textContent : '';
  }
  // The boxes with unsaved text; the one just sent counts if it was typed in since.
  function unsaved(sent, text) {
    return Array.prototype.filter.call(memories().querySelectorAll('textarea'), function (t) {
      return t.value !== (t.form === sent ? text : stored(t));
    });
  }
  function drawMemories(html, sent, action, text) {
    var kept = unsaved(sent, text);
    var own = sent.elements.id ? sent.elements.id.value : '';
    memories().outerHTML = html;
    var now = memories();
    kept.forEach(function (t) {
      var box = document.getElementById(t.id);
      if (!box) return;
      box.value = t.value;
      var edit = box.closest('details');
      if (edit) edit.open = true;
    });
    var box = action === 'add' ? document.getElementById('bot-memory-new') : document.getElementById('bot-memory-' + own);
    var edit = box && box.closest('details');
    var to = edit && !edit.open ? edit.querySelector('summary') : box;
    (action === 'add' || action === 'edit' ? to || now.querySelector('h3') : now.querySelector('h3')).focus();
  }
  if (sheet) {
    sheet.addEventListener('submit', function (e) {
      var form = e.target;
      // The other forms of a sheet load the page.
      if (!memories() || !memories().contains(form)) return;
      e.preventDefault();
      var action = e.submitter ? e.submitter.value : 'add';
      var fields = new FormData(form, e.submitter);
      disable(form, true);
      post('/memory', fields).then(function (v) { return v.html; }, function (error) {
        if (error.answer && error.answer.html) return error.answer.html;
        throw error;
      }).then(function (html) {
        drawMemories(html, form, action, fields.get('text'));
        return refresh(); // the conversation shows the same memories
      }).catch(function (error) { disable(form, false); toast(error); });
    });
    sheet.addEventListener('click', function (e) {
      var cancel = e.target.closest('[data-bot-cancel]');
      if (!cancel) return;
      e.preventDefault();
      var edit = cancel.closest('details');
      edit.querySelector('textarea').value = edit.querySelector('.bot-memory-line').textContent;
      edit.open = false;
      edit.querySelector('summary').focus();
    });
  }

  setInterval(function () {
    if (!document.hidden && !source && !sending && !acting) refresh(true);
  }, 5000);
  document.addEventListener('visibilitychange', function () {
    if (document.hidden) return;
    tellRead();
    if (!source && !sending && !acting) refresh(true);
  });

  files.onchange = controls;
  if (!box.value) box.value = sessionStorage.getItem(draftKey) || '';
  grow();
  follow(shown);
  tellRead();
  toEnd();
  if (!document.querySelector('.bot-sheet')) box.focus({ preventScroll: true });
})();
