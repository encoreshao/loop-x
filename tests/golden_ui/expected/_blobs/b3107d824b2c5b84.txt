(function() {
  var dialog = document.getElementById('search-dialog');
  var input = document.getElementById('search-input');
  var list = document.getElementById('search-results');
  var empty = dialog.querySelector('.search-empty');
  var trigger = document.getElementById('search-trigger');
  var items = Array.prototype.slice.call(list.children);
  var shown = [], current = -1;

  // Lower is better: the label starts with the query, then one of its words does,
  // then it is somewhere in the label, then only the parent page matches.
  function rank(item, query) {
    var label = item.querySelector('.search-item-label').textContent.toLowerCase();
    if (label.indexOf(query) === 0) return 0;
    if (label.indexOf(' ' + query) >= 0) return 1;
    return label.indexOf(query) >= 0 ? 2 : 3;
  }
  function select(n) {
    if (shown[current]) shown[current].setAttribute('aria-selected', 'false');
    current = n;
    var item = shown[n];
    if (!item) { input.removeAttribute('aria-activedescendant'); return; }
    item.setAttribute('aria-selected', 'true');
    input.setAttribute('aria-activedescendant', item.id);
    item.scrollIntoView({block: 'nearest'});
  }
  function filter() {
    var query = input.value.trim().toLowerCase().replace(/\s+/g, ' ');
    var words = query.split(' ');
    if (shown[current]) shown[current].setAttribute('aria-selected', 'false');
    shown = items.filter(function(item) {
      if (!query) return item.hasAttribute('data-top');
      var terms = item.getAttribute('data-terms');
      return words.every(function(word) { return terms.indexOf(word) >= 0; });
    });
    if (query) {
      shown = shown
        .map(function(item, n) { return {item: item, n: n, rank: rank(item, query)}; })
        .sort(function(a, b) { return a.rank - b.rank || a.n - b.n; })
        .map(function(entry) { return entry.item; });
    }
    items.forEach(function(item) { item.hidden = true; });
    shown.forEach(function(item) { item.hidden = false; list.appendChild(item); });
    list.hidden = !shown.length;
    empty.hidden = !!shown.length;
    list.scrollTop = 0;
    current = -1;
    select(shown.length ? 0 : -1);
  }
  function open() {
    input.value = '';
    dialog.showModal();
    filter();
    input.focus();
  }

  trigger.addEventListener('click', open);
  dialog.querySelector('.search-close').addEventListener('click', function() { dialog.close(); });
  // The dialog has no padding, so a click on the element itself is on its backdrop.
  dialog.addEventListener('click', function(ev) { if (ev.target === dialog) dialog.close(); });
  list.addEventListener('click', function(ev) {
    // A link to another tab of this page may not reload it, so close the popup first.
    if (ev.target.closest('a') && !ev.metaKey && !ev.ctrlKey && !ev.shiftKey) dialog.close();
  });
  list.addEventListener('mousemove', function(ev) {
    var n = shown.indexOf(ev.target.closest('.search-item'));
    if (n >= 0 && n !== current) select(n);
  });
  input.addEventListener('input', filter);
  input.addEventListener('keydown', function(ev) {
    // Enter and the arrows belong to the input method while it is composing.
    if (ev.isComposing || !shown.length) return;
    if (ev.key === 'ArrowDown') select((current + 1) % shown.length);
    else if (ev.key === 'ArrowUp') select((current - 1 + shown.length) % shown.length);
    else if (ev.key === 'Enter') shown[current].click();
    else return;
    ev.preventDefault();
  });
  document.addEventListener('keydown', function(ev) {
    if (ev.key.toLowerCase() !== 'k' || ev.metaKey === ev.ctrlKey || ev.altKey || ev.shiftKey || ev.repeat) return;
    // Ctrl+K deletes to the end of the line in a Mac text field.
    if (ev.ctrlKey && /Mac/.test(navigator.platform) && ev.target.closest('input, textarea, [contenteditable]')) return;
    ev.preventDefault();
    if (dialog.open) dialog.close(); else open();
  });
})();
