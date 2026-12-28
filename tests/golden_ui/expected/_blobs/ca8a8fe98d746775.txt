/* The files attached to the message that is being written: chips above the box, added with
   the button, by dropping them on the conversation or by pasting an image. Each is sent to
   the server at once. The list is kept for the tab, so that it survives a reload. */
window.loopxBotFiles = function (composer) {
  var root = composer.closest('[data-bot]');
  var url = root.getAttribute('data-bot');
  var row = composer.querySelector('[data-bot-files]');
  var note = composer.querySelector('[data-bot-files-note]');
  var input = composer.querySelector('[data-bot-file-input]');
  var button = composer.querySelector('[data-bot-attach]');
  var drop = root.querySelector('[data-bot-drop]');
  var words = JSON.parse(row.getAttribute('data-words'));
  var key = 'loopx-bot-files:' + url;
  var items = []; // {name, state: 'reading' | 'ready' | 'failed', id, label, cut, error, el}
  var api = { ids: ids, ready: ready, clear: clear, onchange: function () {} };

  function ids() { return items.filter(function (i) { return i.state === 'ready'; }).map(function (i) { return i.id; }); }
  function ready() { return items.every(function (i) { return i.state === 'ready'; }); }

  function changed() {
    row.hidden = !items.length;
    if (!items.length) note.hidden = true;
    var kept = items.filter(function (i) { return i.state === 'ready'; });
    sessionStorage.setItem(key, JSON.stringify(kept.map(function (i) {
      return { id: i.id, name: i.name, label: i.label, cut: i.cut };
    })));
    api.onchange();
  }
  function clear() {
    items.forEach(function (i) { i.el.remove(); });
    items = [];
    changed();
  }

  function part(tag, name, text) {
    var el = document.createElement(tag);
    el.className = name;
    if (text) el.textContent = text;
    return el;
  }
  function draw(item) {
    var el = item.el;
    el.className = 'bot-file is-' + item.state;
    var about = item.state === 'reading' ? words.reading
      : item.state === 'failed' ? item.error
      : item.cut ? item.label + ' · ' + words.cut : item.label;
    var lines = part('span', 'bot-file-lines');
    lines.append(part('span', 'bot-file-name', item.name), part('span', 'bot-file-about', about));
    el.replaceChildren();
    if (item.state === 'reading') el.append(part('span', 'md-spinner md-spinner-pill'));
    lines.lastChild.setAttribute('role', 'status');
    var remove = part('button', 'bot-file-remove');
    remove.type = 'button';
    remove.title = words.remove.replace('{name}', item.name);
    remove.setAttribute('aria-label', remove.title);
    remove.innerHTML = "<svg class='icon' aria-hidden='true'><use href='#i-close'/></svg>";
    remove.addEventListener('click', function () { take(item); });
    el.append(lines, remove);
  }

  function take(item) {
    items = items.filter(function (i) { return i !== item; });
    item.el.remove();
    changed();
    button.focus();
    if (item.id) forget(item.id);
  }
  // It goes after a day anyway, so a failure needs no message.
  function forget(id) {
    var body = new URLSearchParams({ csrf_token: composer.elements.csrf_token.value });
    fetch(url + '/files/' + id + '/remove', { method: 'POST', body: body, headers: { 'X-Requested-With': 'fetch' } }).catch(function () {});
  }

  function show(item) {
    item.el = document.createElement('li');
    items.push(item);
    row.append(item.el);
    draw(item);
  }

  function add(file) {
    if (items.length >= words.max) { if (window.loopxToast) window.loopxToast(words.tooMany, false); return; }
    var item = { name: file.name || words.pasted, state: 'reading' };
    show(item);
    if (!row.hasAttribute('data-private')) {
      row.setAttribute('data-private', '');
      note.hidden = false;
    }
    changed();
    send(file, item).then(function (v) {
      item.id = v.id;
      if (items.indexOf(item) < 0) { forget(v.id); return; }
      item.state = 'ready';
      item.name = v.name;
      item.label = v.label;
      item.cut = v.cut;
      draw(item);
      changed();
    }, function (error) {
      item.state = 'failed';
      item.error = error.message;
      draw(item);
      changed();
    });
  }
  function send(file, item) {
    if (file.size > words.maxBytes) return Promise.reject(new Error(words.tooLarge));
    return fetch('/api' + url + '/files', {
      method: 'POST', body: file,
      headers: { 'Content-Type': 'application/octet-stream', 'X-File-Name': encodeURIComponent(item.name) }
    }).then(function (r) {
      return r.json().then(function (v) {
        if (!r.ok) throw new Error(v.error || words.failed);
        return v;
      }, function () { throw new Error(words.failed); });
    }, function () { throw new Error(words.failed); });
  }
  function addAll(files) { Array.prototype.forEach.call(files, add); }

  button.addEventListener('click', function () { input.click(); });
  input.addEventListener('change', function () { addAll(input.files); input.value = ''; });
  composer.addEventListener('paste', function (e) {
    var files = e.clipboardData ? e.clipboardData.files : [];
    // A copied table is an image too, but its text is what is wanted. A file copied in
    // Finder has its name as text, and no HTML.
    if (!files.length || (e.clipboardData.getData('text/plain') && e.clipboardData.getData('text/html'))) return;
    e.preventDefault();
    addAll(files);
  });

  function holdsFiles(e) { return !!e.dataTransfer && Array.prototype.indexOf.call(e.dataTransfer.types, 'Files') >= 0; }
  var depth = 0; // each element under the pointer has its own enter and leave
  function over(e) {
    if (!holdsFiles(e) || document.querySelector('.bot-sheet')) return;
    e.preventDefault();
    if (e.type === 'dragenter') depth++;
    if (drop.hidden) {
      var area = (document.querySelector('.main-scroll') || document.documentElement).getBoundingClientRect();
      ['top', 'left', 'width', 'height'].forEach(function (side) { drop.style[side] = area[side] + 'px'; });
    }
    drop.hidden = false;
  }
  window.addEventListener('dragenter', over);
  window.addEventListener('dragover', over);
  window.addEventListener('dragleave', function (e) {
    if (holdsFiles(e) && --depth <= 0) { depth = 0; drop.hidden = true; }
  });
  window.addEventListener('drop', function (e) {
    if (!holdsFiles(e)) return;
    e.preventDefault(); // or the window would open the file
    depth = 0;
    if (drop.hidden) return;
    drop.hidden = true;
    addAll(e.dataTransfer.files);
  });

  // Only what the server still has: a new conversation removes them.
  var there = row.getAttribute('data-unsent').split(' ');
  var stored = [];
  try { stored = JSON.parse(sessionStorage.getItem(key)) || []; } catch (e) { /* nothing kept */ }
  stored.forEach(function (f) {
    if (there.indexOf(f.id) >= 0) show({ name: f.name, state: 'ready', id: f.id, label: f.label, cut: f.cut });
  });
  changed();
  return api;
};
