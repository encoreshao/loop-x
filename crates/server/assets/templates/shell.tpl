<!doctype html>
<html lang="⟦i18n.html_lang(current_lang)⟧">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>⟦html.escape(title)⟧</title>
<link rel="icon" href="/favicon.ico?v=⟦_favicon_version()⟧" type="image/x-icon">
<link rel="preconnect" href="https://fonts.googleapis.com">
<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>
<link href="https://fonts.googleapis.com/css2?⟦_GOOGLE_FONTS_FAMILIES_PARAM⟧&display=swap" rel="stylesheet">
<style>⟦_STYLE⟧</style>
<script>⟦_TEXT_REVEAL_SCRIPT⟧
⟦_chat_tool_chips_js()⟧
⟦_chat_pending_card_js()⟧
(function() {
  if (localStorage.getItem('loop-dashboard-sidebar') === '1') {
    document.documentElement.classList.add('collapsed');
  }
  // AI side panel (see _ai_panel_html): reopen it, at its saved width,
  // before first paint so navigating between pages never flashes it shut.
  try {
    if (localStorage.getItem('loop-ai-panel-open') === '1') {
      document.documentElement.classList.add('ai-panel-open');
    }
    var aiPanelWidth = parseInt(localStorage.getItem('loop-ai-panel-width'), 10);
    if (aiPanelWidth >= 320 && aiPanelWidth <= 720) {
      document.documentElement.style.setProperty('--ai-panel-width', aiPanelWidth + 'px');
    }
  } catch (e) {}
  // Settings page's Appearance tab (see render_general_settings_page): color mode stays
  // absent for "Auto" - only an explicit light/dark choice ever gets
  // written here, so @media (prefers-color-scheme) in _STYLE keeps
  // driving the "Auto" case untouched. Accent and font both always get
  // set (defaulting to 'default'/'system' - the SF system font on the macOS palette - when
  // nothing's been chosen yet), since every choice for either, including
  // the defaults, is its own named CSS attribute selector with no
  // "absence" branch.
  var colorMode = localStorage.getItem('loop-dashboard-color-mode');
  if (colorMode === 'light' || colorMode === 'dark') {
    document.documentElement.setAttribute('data-color-mode', colorMode);
  }
  var accent = localStorage.getItem('loop-dashboard-accent');
  document.documentElement.setAttribute('data-accent', accent || 'indigo');
  var font = localStorage.getItem('loop-dashboard-font');
  document.documentElement.setAttribute('data-font', font || 'system');⟦refresh_schedule_script⟧
})();⟦refresh_note_script⟧
(function() {
  function closeAll(except) {
    document.querySelectorAll('.custom-select.is-open').forEach(function(root) {
      if (root === except) return;
      root.classList.remove('is-open');
      var menu = root.querySelector('.custom-select-menu');
      if (menu) menu.hidden = true;
      var trigger = root.querySelector('.custom-select-trigger');
      if (trigger) trigger.setAttribute('aria-expanded', 'false');
    });
  }
  // Turns a native <select> into the same pop-up menu the server-rendered
  // .custom-select uses, for selects that are filled in by page scripts
  // (e.g. the Block Kit Builder's). Dispatch 'loopx:sync' on the select after
  // changing its options or value from script to refresh the menu and label.
  window.loopxCustomSelect = function(native) {
    var root = native.parentNode.classList.contains('custom-select') ? native.parentNode : null;
    if (!root) {
      root = document.createElement('div');
      root.className = 'custom-select';
      native.parentNode.insertBefore(root, native);
      root.appendChild(native);
      native.classList.add('custom-select-native');
      root.insertAdjacentHTML('beforeend',
        "<button type='button' class='custom-select-trigger' aria-haspopup='listbox' aria-expanded='false'>" +
        "<span class='custom-select-value'></span><svg class='icon' aria-hidden='true'><use href='#i-unfold_more'/></svg></button>" +
        "<div class='custom-select-menu' role='listbox' hidden></div>");
      native.addEventListener('loopx:sync', function() { window.loopxCustomSelect(native); });
    }
    var menu = root.querySelector('.custom-select-menu');
    menu.textContent = '';
    var label = '';
    Array.prototype.forEach.call(native.options, function(opt) {
      var div = document.createElement('div');
      div.className = 'custom-select-option' + (opt.value === native.value ? ' is-selected' : '');
      div.setAttribute('role', 'option');
      div.tabIndex = -1;
      div.setAttribute('data-value', opt.value);
      div.textContent = opt.textContent;
      if (opt.value === native.value) label = opt.textContent;
      menu.appendChild(div);
    });
    root.querySelector('.custom-select-value').textContent = label;
  };
  // The chat's model pick, kept per browser for the CLI it was made for: the
  // server ignores it once Settings selects another CLI.
  var CHAT_MODEL_KEY = 'loopx-chat-model';
  window.loopxChatModel = function() {
    try {
      var saved = JSON.parse(localStorage.getItem(CHAT_MODEL_KEY) || 'null');
      return saved && saved.cli && saved.model ? saved : null;
    } catch (e) { return null; }
  };
  document.addEventListener('DOMContentLoaded', function() {
    document.querySelectorAll('[data-chat-model]').forEach(function(picker) {
      var cli = picker.getAttribute('data-cli');
      var select = picker.querySelector('select');
      var custom = picker.querySelector('input');
      var saved = window.loopxChatModel();
      if (saved && saved.cli === cli) {
        var listed = Array.prototype.some.call(select.options, function(o) { return o.value === saved.model; });
        select.value = listed ? saved.model : '__custom';
        if (!listed) custom.value = saved.model;
      }
      function save() {
        var model = select.value === '__custom' ? custom.value.trim() : select.value;
        localStorage.setItem(CHAT_MODEL_KEY, JSON.stringify({ cli: cli, model: model }));
      }
      function showCustom() { custom.hidden = select.value !== '__custom'; }
      showCustom();
      window.loopxCustomSelect(select);
      select.addEventListener('change', function() {
        showCustom();
        save();
        if (!custom.hidden) custom.focus();
      });
      custom.addEventListener('input', save);
    });
  });
  // "Notify via": a pull-down that toggles each item's checkmark and stays
  // open, like a macOS menu with several checkable items.
  function toggleOption(root, option) {
    var native = root.querySelector('.custom-select-native');
    var on = !option.classList.contains('is-selected');
    option.classList.toggle('is-selected', on);
    var labels = [];
    root.querySelectorAll('.custom-select-option').forEach(function(o) {
      var selected = o.classList.contains('is-selected');
      if (selected) labels.push(o.getAttribute('data-label'));
      Array.prototype.forEach.call(native.options, function(opt) {
        if (opt.value === o.getAttribute('data-value')) opt.selected = selected;
      });
    });
    root.querySelector('.custom-select-value').textContent = labels.length ? labels.join(', ') : root.getAttribute('data-empty');
    native.dispatchEvent(new Event('change', { bubbles: true }));
  }
  function selectOption(root, option) {
    if (root.classList.contains('custom-multi-select')) { toggleOption(root, option); return; }
    var native = root.querySelector('.custom-select-native');
    var valueEl = root.querySelector('.custom-select-value');
    root.querySelectorAll('.custom-select-option').forEach(function(o) { o.classList.remove('is-selected'); });
    option.classList.add('is-selected');
    if (native) {
      native.value = option.getAttribute('data-value');
      // Setting .value in JS never fires a native 'change' event, so any
      // onchange="..." attribute on the <select> itself (e.g. the schedule
      // editor's frequency dropdown) would otherwise never run when picked
      // through this custom UI - only via direct keyboard/native use.
      native.dispatchEvent(new Event('change', { bubbles: true }));
    }
    if (valueEl) valueEl.textContent = option.textContent;
  }
  document.addEventListener('click', function(ev) {
    var trigger = ev.target.closest('.custom-select-trigger');
    if (trigger) {
      var root = trigger.closest('.custom-select');
      var wasOpen = root.classList.contains('is-open');
      closeAll(root);
      root.classList.toggle('is-open', !wasOpen);
      var menu = root.querySelector('.custom-select-menu');
      if (menu) {
        menu.hidden = wasOpen;
        if (!wasOpen) {
          // Like a macOS pop-up button: the menu opens over the trigger with
          // the selected option sitting on it, clamped to the viewport.
          var rect = trigger.getBoundingClientRect();
          var multi = root.classList.contains('custom-multi-select');
          var sel = multi ? null : menu.querySelector('.is-selected');
          menu.style.minWidth = rect.width + 'px';
          menu.style.left = rect.left + 'px';
          menu.style.top = rect.top + 'px';
          var top = multi ? rect.bottom + 4 : rect.top;
          if (sel) {
            menu.scrollTop = sel.offsetTop - (menu.clientHeight - sel.offsetHeight) / 2;
            var delta = sel.getBoundingClientRect().top - menu.getBoundingClientRect().top;
            top = rect.top - delta + (rect.height - sel.offsetHeight) / 2;
          }
          var maxTop = window.innerHeight - menu.offsetHeight - 8;
          menu.style.top = Math.max(8, Math.min(top, maxTop)) + 'px';
          // Move focus into the listbox itself (selected option, or the
          // first one) - without this, a keyboard user who opens the menu
          // via Enter/Space has no way to reach the options at all, since
          // the real <select> behind them is display:none and the options
          // themselves aren't in the tab order until the menu is open.
          var toFocus = sel || menu.querySelector('.is-selected') || menu.querySelector('.custom-select-option');
          if (toFocus) toFocus.focus({ preventScroll: true });
        }
      }
      trigger.setAttribute('aria-expanded', String(!wasOpen));
      return;
    }
    var option = ev.target.closest('.custom-select-option');
    if (option) {
      var optRoot = option.closest('.custom-select');
      selectOption(optRoot, option);
      if (!optRoot.classList.contains('custom-multi-select')) closeAll(null);
      return;
    }
    if (!ev.target.closest('.custom-select')) closeAll(null);
  });
  // Tabbing away from an open menu (rather than clicking outside, or
  // Escape) reached no code path at all before this - the menu would stay
  // open, detached from whatever now has focus.
  document.addEventListener('focusout', function(ev) {
    var root = ev.target.closest && ev.target.closest('.custom-select');
    if (!root) return;
    setTimeout(function() {
      if (!root.contains(document.activeElement)) closeAll(null);
    }, 0);
  });
  document.addEventListener('keydown', function(ev) {
    var option = ev.target.closest('.custom-select-option');
    if (option) {
      var root = option.closest('.custom-select');
      var trigger = root.querySelector('.custom-select-trigger');
      var opts = Array.prototype.slice.call(root.querySelectorAll('.custom-select-option'));
      var idx = opts.indexOf(option);
      if (ev.key === 'ArrowDown') {
        ev.preventDefault();
        (opts[idx + 1] || opts[0]).focus();
      } else if (ev.key === 'ArrowUp') {
        ev.preventDefault();
        (opts[idx - 1] || opts[opts.length - 1]).focus();
      } else if (ev.key === 'Enter' || ev.key === ' ') {
        ev.preventDefault();
        selectOption(root, option);
        if (!root.classList.contains('custom-multi-select')) {
          closeAll(null);
          if (trigger) trigger.focus();
        }
      } else if (ev.key === 'Escape') {
        ev.preventDefault();
        closeAll(null);
        if (trigger) trigger.focus();
      } else if (ev.key === 'Tab') {
        closeAll(null);
      }
      return;
    }
    var trigger = ev.target.closest('.custom-select-trigger');
    if (trigger && (ev.key === 'ArrowDown' || ev.key === 'ArrowUp')) {
      var root = trigger.closest('.custom-select');
      if (!root.classList.contains('is-open')) {
        ev.preventDefault();
        trigger.click();
      }
      return;
    }
    if (ev.key === 'Escape') closeAll(null);
  });
  // The schedule editor's Daily/Weekly/Monthly frequency dropdown toggles
  // which of its own sibling controls (the weekday checkboxes vs. the
  // day-of-month dropdown) are visible - delegated the same way every
  // other interactive bit on this page is, rather than an inline
  // onchange="..." attribute, since picking a custom-dropdown option only
  // fires a real 'change' event on the underlying native <select> (see
  // selectOption above), which this listener catches either way.
  document.addEventListener('change', function(ev) {
    var select = ev.target.closest("select[name='frequency']");
    if (!select) return;
    var form = select.closest('form');
    if (!form) return;
    var freq = select.value.toLowerCase();
    var weekly = form.querySelector('.weekly-controls');
    var monthly = form.querySelector('.monthly-controls');
    var hourly = form.querySelector('.hourly-controls');
    var time = form.querySelector('.time-control');
    if (weekly) weekly.style.display = (freq === 'weekly') ? '' : 'none';
    if (monthly) monthly.style.display = (freq === 'monthly') ? '' : 'none';
    if (hourly) hourly.style.display = (freq === 'hourly') ? '' : 'none';
    if (time) time.style.display = (freq === 'hourly') ? 'none' : '';
  });
})();
(function() {
  // Deferred to DOMContentLoaded because this whole <script> block is
  // emitted in <head> (see _render_shell), before #activity-composer-form
  // and #activity-message-list exist further down the rendered page -
  // looking them up eagerly here would always find null and the guard
  // below would silently no-op on every page load, matching the pattern
  // already used elsewhere in this file (e.g. the topbar-page-title and
  // data-lazy-load blocks).
  document.addEventListener('DOMContentLoaded', function() {
    var form = document.getElementById('activity-composer-form');
    var list = document.getElementById('activity-message-list');
    if (!form || !list) return;

    // The Dashboard thread scrolls with the main card (#main-scroll, see
    // .main-scroll), not inside its own panel, so "bottom" means the
    // card's bottom.
    var chatPage = document.querySelector('.chat-page');
    var scroller = document.getElementById('main-scroll');
    function scrollToBottom() {
      scroller.scrollTo(0, scroller.scrollHeight);
    }
    // Saved-document links (/chat-docs/<name>) open in the right-hand panel
    // rather than downloading; the panel's own button still downloads.
    // Server-rendered, sanitized markdown goes in via innerHTML; the title is
    // link text, set via textContent.
    var docPanel = document.getElementById('doc-panel');
    if (docPanel) {
      var docRoot = document.documentElement;
      var docTitle = docPanel.querySelector('[data-doc-title]');
      var docBody = docPanel.querySelector('[data-doc-body]');
      var docDownload = docPanel.querySelector('[data-doc-download]');
      var docFailed = ⟦json.dumps(_t('Could not load the document.'))⟧;
      var docCopy = docPanel.querySelector('[data-doc-copy]');
      var docCopyIcon = docPanel.querySelector('[data-doc-copy-icon] use');
      var docCopyLabel = docPanel.querySelector('[data-doc-copy-label]');
      var docCopyText = docCopyLabel.textContent;
      var docCopiedText = ⟦json.dumps(_t('Copied'))⟧;
      var docRaw = '';
      var docCopyTimer = null;
      function resetCopy() {
        clearTimeout(docCopyTimer);
        docCopyIcon.setAttribute('href', '#i-content_copy');
        docCopyLabel.textContent = docCopyText;
      }
      docCopy.addEventListener('click', function() {
        // Raw markdown, so pasting elsewhere keeps the document's own formatting.
        var text = docRaw || docBody.innerText;
        var done = function() {
          docCopyIcon.setAttribute('href', '#i-check');
          docCopyLabel.textContent = docCopiedText;
          if (window.loopxToast) window.loopxToast(docCopiedText, true);
          clearTimeout(docCopyTimer);
          docCopyTimer = setTimeout(resetCopy, 1800);
        };
        if (navigator.clipboard && navigator.clipboard.writeText) {
          navigator.clipboard.writeText(text).then(done, function() {});
        } else {
          var ta = document.createElement('textarea');
          ta.value = text;
          ta.style.position = 'fixed';
          ta.style.opacity = '0';
          document.body.appendChild(ta);
          ta.select();
          try { if (document.execCommand('copy')) done(); } catch (e) {}
          document.body.removeChild(ta);
        }
      });
      function closeDoc() { docRoot.classList.remove('doc-panel-open'); }
      docPanel.querySelector('[data-doc-close]').addEventListener('click', closeDoc);
      document.addEventListener('keydown', function(ev) { if (ev.key === 'Escape') closeDoc(); });
      document.addEventListener('click', function(ev) {
        var link = ev.target.closest && ev.target.closest('a[href^="/chat-docs/"]');
        if (!link || !link.closest('.chat-thread') || ev.metaKey || ev.ctrlKey || ev.shiftKey) return;
        ev.preventDefault();
        var href = link.getAttribute('href');
        docTitle.textContent = link.textContent.trim() || href.split('/').pop();
        docDownload.setAttribute('href', href);
        docDownload.setAttribute('download', href.split('/').pop());
        docBody.textContent = '';
        docRaw = '';
        resetCopy();
        docRoot.classList.remove('file-panel-open');
        docRoot.classList.add('doc-panel-open');
        fetch(href).then(function(r) { return r.ok ? r.text() : ''; })
          .then(function(raw) { docRaw = raw; }).catch(function() {});
        fetch(href + '?fragment=1').then(function(r) {
          if (!r.ok) throw new Error(r.status);
          return r.text();
        }).then(function(markup) { docBody.innerHTML = markup; })
          .catch(function() { docBody.textContent = docFailed; });
      });
    }

    // The Google file preview panel (#file-panel). A gdocs/gsheets/slides
    // tool result that names a file (a 'loopx:file-ref' event from the live
    // tool chips or an approved card) opens it; the panel keeps the most
    // recent file active plus a tab per other file this chat touched (the
    // stored chips carry data-file-* so they are known after a reload too,
    // but nothing is fetched until a file is touched or a tab clicked).
    // Closing is remembered only until the next touch. Refresh re-fetches
    // the active file's fragment and never posts into the conversation.
    var syncFileTabs = function() {};
    var filePanel = document.getElementById('file-panel');
    if (filePanel) {
      var fileRoot = document.documentElement;
      var fileTabs = filePanel.querySelector('[data-file-tabs]');
      var fileBody = filePanel.querySelector('[data-file-body]');
      var fileLoading = ⟦json.dumps(_t('Loading…'))⟧;
      var fileFailed = ⟦json.dumps(_t('Could not load the preview.'))⟧;
      var fileNouns = { doc: ⟦json.dumps(_t('Document'))⟧, sheet: ⟦json.dumps(_t('Spreadsheet'))⟧, deck: ⟦json.dumps(_t('Presentation'))⟧ };
      var files = [];
      var activeFile = null;
      var fileSeq = 0;
      var fileKey = function(f) { return f.kind + ':' + f.account + ':' + f.file; };
      var validFileRef = function(r) {
        return !!r && /^(doc|sheet|deck)$/.test(String(r.kind)) &&
          /^[a-z0-9][a-z0-9-]{0,47}$/.test(String(r.account)) &&
          /^[A-Za-z0-9_-]{1,200}$/.test(String(r.file));
      };
      var rememberFile = function(r) {
        if (!validFileRef(r)) return null;
        var key = fileKey(r);
        for (var i = 0; i < files.length; i++) if (fileKey(files[i]) === key) return files[i];
        var f = { kind: String(r.kind), account: String(r.account), file: String(r.file), title: '' };
        files.push(f);
        return f;
      };
      var renderFileTabs = function() {
        fileTabs.textContent = '';
        files.forEach(function(f) {
          var tab = document.createElement('button');
          var on = f === activeFile;
          tab.type = 'button';
          tab.className = 'file-tab' + (on ? ' is-active' : '');
          tab.setAttribute('role', 'tab');
          tab.setAttribute('aria-selected', on ? 'true' : 'false');
          tab.textContent = f.title || fileNouns[f.kind] || f.kind;
          tab.title = tab.textContent;
          tab.addEventListener('click', function() { showFile(f); });
          fileTabs.appendChild(tab);
        });
        var current = fileTabs.querySelector('.is-active');
        if (current && current.scrollIntoView) current.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      };
      var loadFile = function(f) {
        var seq = ++fileSeq;
        fileBody.setAttribute('aria-busy', 'true');
        fileBody.innerHTML = "<div class='file-preview-loading'><span class='file-preview-spinner' aria-hidden='true'></span><span></span></div>";
        fileBody.querySelector('.file-preview-loading span:last-child').textContent = fileLoading;
        var query = '?session=' + encodeURIComponent(sessionInput ? sessionInput.value : '') +
          '&kind=' + encodeURIComponent(f.kind) + '&account=' + encodeURIComponent(f.account) +
          '&file=' + encodeURIComponent(f.file);
        fetch('/chat/preview' + query, { cache: 'no-store', credentials: 'same-origin' })
          .then(function(r) { if (!r.ok) throw new Error(r.status); return r.text(); })
          .then(function(markup) {
            if (seq !== fileSeq) return;
            // Server-rendered fragment: every file text is escaped there.
            fileBody.innerHTML = markup;
            var head = fileBody.querySelector('[data-file-title]');
            var title = head ? head.getAttribute('data-file-title') : '';
            if (title) { f.title = title; renderFileTabs(); }
          })
          .catch(function() { if (seq === fileSeq) fileBody.textContent = fileFailed; })
          .then(function() { if (seq === fileSeq) fileBody.removeAttribute('aria-busy'); });
      };
      var showFile = function(f) {
        activeFile = f;
        fileRoot.classList.remove('doc-panel-open');
        fileRoot.classList.add('file-panel-open');
        renderFileTabs();
        loadFile(f);
      };
      var touchFile = function(r) {
        var f = rememberFile(r);
        if (f) showFile(f);
      };
      var chipRef = function(chip) {
        return {
          kind: chip.getAttribute('data-file-kind'),
          account: chip.getAttribute('data-file-account'),
          file: chip.getAttribute('data-file-id')
        };
      };
      // Every file a stored chip names joins the tab strip (without a fetch).
      syncFileTabs = function() {
        var before = files.length;
        list.querySelectorAll('.tool-chip-file[data-file-kind]').forEach(function(chip) { rememberFile(chipRef(chip)); });
        if (files.length !== before && fileRoot.classList.contains('file-panel-open')) renderFileTabs();
      };
      syncFileTabs();
      list.addEventListener('loopx:file-ref', function(ev) { touchFile(ev.detail); });
      var openChip = function(ev) {
        var chip = ev.target.closest && ev.target.closest('.tool-chip-file[data-file-kind]');
        if (!chip || !list.contains(chip)) return false;
        touchFile(chipRef(chip));
        return true;
      };
      list.addEventListener('click', openChip);
      list.addEventListener('keydown', function(ev) {
        if ((ev.key === 'Enter' || ev.key === ' ') && openChip(ev)) ev.preventDefault();
      });
      filePanel.querySelector('[data-file-close]').addEventListener('click', function() {
        fileRoot.classList.remove('file-panel-open');
      });
      filePanel.addEventListener('click', function(ev) {
        if (ev.target.closest && ev.target.closest('[data-refresh]') && activeFile) loadFile(activeFile);
      });
    }

    // Open on the most recent messages, not the top of a long thread.
    if (!chatPage || !chatPage.classList.contains('is-empty')) scrollToBottom();

    // Suggestion chips pre-fill the composer rather than sending, so a
    // chip like "Run an issue" can never kick off a real run by itself -
    // the user still reviews/completes the text and presses send.
    var composerTextarea = form.querySelector("[name='text']");
    function autoGrow() {
      if (!composerTextarea) return;
      composerTextarea.style.height = 'auto';
      composerTextarea.style.height = composerTextarea.scrollHeight + 'px';
    }
    if (composerTextarea) composerTextarea.addEventListener('input', autoGrow);
    var menuToggle = form.querySelector('[data-chat-menu-toggle]');
    var menu = form.querySelector('#chat-menu');
    function setMenu(open) {
      if (!menu || !menuToggle) return;
      menu.hidden = !open;
      menuToggle.setAttribute('aria-expanded', open ? 'true' : 'false');
    }
    if (menuToggle && menu) {
      menuToggle.addEventListener('click', function(e) {
        e.stopPropagation();
        setMenu(menu.hidden);
        if (!menu.hidden) { var first = menu.querySelector('.chat-menu-item'); if (first) first.focus(); }
      });
      document.addEventListener('click', function(e) {
        if (!menu.hidden && !menu.contains(e.target)) setMenu(false);
      });
      form.addEventListener('keydown', function(e) {
        if (menu.hidden) return;
        if (e.key === 'Escape') { setMenu(false); menuToggle.focus(); return; }
        if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
        var items = Array.prototype.slice.call(menu.querySelectorAll('.chat-menu-item'));
        var i = items.indexOf(document.activeElement);
        i = e.key === 'ArrowDown' ? (i + 1) % items.length : (i - 1 + items.length) % items.length;
        items[i].focus();
        e.preventDefault();
      });
    }
    form.querySelectorAll('[data-chat-suggestion]').forEach(function(chip) {
      chip.addEventListener('click', function() {
        setMenu(false);
        if (!composerTextarea) return;
        composerTextarea.value = chip.getAttribute('data-chat-suggestion');
        autoGrow();
        composerTextarea.focus();
        composerTextarea.setSelectionRange(composerTextarea.value.length, composerTextarea.value.length);
      });
    });

    // .activity-composer is pinned to the viewport bottom (see that CSS
    // rule) so the input box is always visible without scrolling - this
    // keeps .activity-messages-grid's reserved margin-bottom equal to the
    // composer's actual rendered height, instead of a guessed constant
    // that goes stale (and starts hiding the last message(s) behind the
    // composer) the moment the composer's height changes - dragging the
    // textarea's resize handle taller, the window resizing, or the
    // sidebar collapsing/expanding all change that height.
    var composer = document.querySelector('.activity-composer');
    var messagesGrid = document.querySelector('.activity-messages-grid');
    if (composer && messagesGrid) {
      var syncComposerSpacing = function() {
        messagesGrid.style.marginBottom = (composer.offsetHeight + 24) + 'px';
        // On narrow windows the file preview panel stacks under the thread
        // and takes over this reserved space (see .file-panel).
        if (chatPage) chatPage.style.setProperty('--composer-space', (composer.offsetHeight + 24) + 'px');
      };
      syncComposerSpacing();
      if (window.ResizeObserver) {
        new ResizeObserver(syncComposerSpacing).observe(composer);
      } else {
        window.addEventListener('resize', syncComposerSpacing);
      }
    }

    function appendBubble(className, whoHtml, text) {
      var ul = list.querySelector('.message-list');
      if (!ul) {
        ul = document.createElement('ul');
        ul.className = 'message-list';
        list.innerHTML = '';
        list.appendChild(ul);
      }
      var li = document.createElement('li');
      li.className = 'message-row ' + (className === 'message-bubble-user' ? 'message-row-user' : 'message-row-loop');
      li.innerHTML =
        "<div class='message-bubble " + className + "'>" +
        "<div class='message-meta'>" + whoHtml + "<span class='message-time'>" + ⟦json.dumps(html.escape(_t('just now')))⟧ + "</span></div>" +
        "<div class='message-text'></div>" +
        "</div>";
      li.querySelector('.message-text').textContent = text;
      ul.appendChild(li);
      scrollToBottom();
      return li.querySelector('.message-text');
    }

    // A bubble built by appendBubble above is a plain-text placeholder for
    // a message that isn't persisted yet - it never gets markdown
    // formatting or a delete button, since building those client-side
    // would duplicate render_markdown and the delete-form markup in JS.
    // This instead re-fetches '/activity/messages/fragment' - the exact
    // same server-rendered markup render_overview_page uses - and swaps
    // it in wholesale, once the message it's waiting on is actually saved
    // (see the two call sites below: right after the user's own message
    // is persisted, and again once the reply finishes streaming).
    // Which chat session this page is showing - '' for a new chat until
    // the server assigns an id on the first send (see POST /activity/chat).
    var sessionInput = form.querySelector("input[name='session']");
    function sessionQuery() {
      return '?session=' + encodeURIComponent(sessionInput ? sessionInput.value : '');
    }
    // The history drawer's list: refreshed after sends so a new session
    // shows up, and again a little later for its AI title, which is
    // generated in the background after the first reply.
    function refreshHistory() {
      var historyList = document.getElementById('chat-history-list');
      if (!historyList) return;
      fetch('/activity/sessions/fragment' + sessionQuery())
        .then(function(response) { return response.text(); })
        .then(function(responseHtml) { historyList.innerHTML = responseHtml; });
    }

    function refreshMessageList() {
      return fetch('/activity/messages/fragment' + sessionQuery())
        .then(function(response) { return response.text(); })
        .then(function(responseHtml) {
          list.innerHTML = responseHtml;
          syncFileTabs();
          scrollToBottom();
        });
    }

    // Per-message actions, delegated on the list because
    // refreshMessageList swaps its whole innerHTML after every send.
    // Copy writes the rendered HTML (text/html, so pasting into Slack/Docs
    // keeps bold, lists, code) alongside the raw markdown (text/plain,
    // from data-raw). navigator.clipboard only exists in a secure context -
    // a dashboard reached over plain http through nginx has none - so the
    // fallback selects a rendered copy and uses execCommand('copy'), which
    // still carries the formatting.
    function copyMessage(textEl) {
      var raw = textEl.getAttribute('data-raw') || textEl.innerText;
      var richHtml = textEl.innerHTML;
      if (navigator.clipboard && window.ClipboardItem && window.isSecureContext) {
        return navigator.clipboard.write([new ClipboardItem({
          'text/html': new Blob([richHtml], { type: 'text/html' }),
          'text/plain': new Blob([raw], { type: 'text/plain' })
        })]);
      }
      return new Promise(function(resolve, reject) {
        var holder = document.createElement('div');
        holder.innerHTML = richHtml;
        holder.style.position = 'fixed';
        holder.style.left = '-9999px';
        document.body.appendChild(holder);
        var range = document.createRange();
        range.selectNodeContents(holder);
        var selection = window.getSelection();
        selection.removeAllRanges();
        selection.addRange(range);
        var ok = false;
        try { ok = document.execCommand('copy'); } catch (e) {}
        selection.removeAllRanges();
        holder.remove();
        ok ? resolve() : reject();
      });
    }

    function flashIcon(button, iconName) {
      var icon = button.querySelector('svg.icon use');
      if (!icon) return;
      var original = icon.getAttribute('href');
      icon.setAttribute('href', '#i-' + iconName);
      button.classList.add('is-done');
      setTimeout(function() { icon.setAttribute('href', original); button.classList.remove('is-done'); }, 1500);
    }

    // Editing a sent message re-asks: the edited text goes out through
    // the composer's normal submit path (live reply and all) as a new
    // turn, and the original stays in the thread untouched.
    function openEditor(row) {
      var bubble = row.querySelector('.message-bubble');
      var textEl = row.querySelector('.message-text');
      if (!bubble || !textEl || row.querySelector('.message-edit-form')) return;
      row.classList.add('is-editing');
      var editor = document.createElement('form');
      editor.className = 'message-edit-form';
      editor.innerHTML =
        "<textarea class='message-edit-input' aria-label='" + ⟦json.dumps(html.escape(_t('Edit message')))⟧ + "'></textarea>" +
        "<div class='message-edit-actions'>" +
        "<button type='button' class='btn btn-neutral' data-edit-cancel>" + ⟦json.dumps(html.escape(_t('Cancel')))⟧ + "</button>" +
        "<button type='submit' class='btn btn-primary'>" + ⟦json.dumps(html.escape(_t('Send')))⟧ + "</button>" +
        "</div>";
      var editInput = editor.querySelector('textarea');
      editInput.value = textEl.getAttribute('data-raw') || textEl.innerText;
      bubble.after(editor);
      function close() { editor.remove(); row.classList.remove('is-editing'); }
      function grow() { editInput.style.height = 'auto'; editInput.style.height = editInput.scrollHeight + 'px'; }
      editInput.addEventListener('input', grow);
      editInput.addEventListener('keydown', function(ev) {
        if (ev.key === 'Escape') { close(); }
        if (ev.key === 'Enter' && !ev.shiftKey) { ev.preventDefault(); editor.requestSubmit ? editor.requestSubmit() : editor.dispatchEvent(new Event('submit', { cancelable: true })); }
      });
      editor.querySelector('[data-edit-cancel]').addEventListener('click', close);
      editor.addEventListener('submit', function(ev) {
        ev.preventDefault();
        var edited = editInput.value.trim();
        if (!edited) return;
        close();
        composerTextarea.value = edited;
        form.requestSubmit ? form.requestSubmit() : form.dispatchEvent(new Event('submit', { cancelable: true }));
      });
      grow();
      editInput.focus();
      editInput.setSelectionRange(editInput.value.length, editInput.value.length);
    }

    // An approval card was handled (see _CHAT_PENDING_CARD_JS): reload the
    // thread for its follow-up message - unless a reply is still streaming,
    // whose own done handler reloads it.
    list.addEventListener('loop-chat-refresh', function() {
      if (!window.__loopActivityChatStreaming) refreshMessageList();
    });

    list.addEventListener('click', function(ev) {
      var copyBtn = ev.target.closest('[data-copy-message]');
      if (copyBtn) {
        var textEl = copyBtn.closest('.message-row').querySelector('.message-text');
        copyMessage(textEl).then(function() { flashIcon(copyBtn, 'check'); if (window.loopxToast) window.loopxToast(⟦json.dumps(_t('Copied'))⟧, true); }, function() { flashIcon(copyBtn, 'error'); });
        return;
      }
      var editBtn = ev.target.closest('[data-edit-message]');
      if (editBtn) openEditor(editBtn.closest('.message-row'));
    });

    var composerInput = form.querySelector("[name='text']");
    if (composerInput) {
      // Textarea default is a literal newline on Enter; match the old
      // single-line input's submit-on-Enter behavior and reserve
      // Shift+Enter for an actual line break.
      composerInput.addEventListener('keydown', function(ev) {
        if (ev.key === 'Enter' && !ev.shiftKey) {
          ev.preventDefault();
          if (activeStop) return;
          form.requestSubmit ? form.requestSubmit() : form.dispatchEvent(new Event('submit', { cancelable: true }));
        }
      });
    }

    // While a reply is being written the send button is the stop button.
    var activeStop = null;
    function setSendMode(button, stop) {
      var label = stop ? ⟦json.dumps(_t('Stop'))⟧ : ⟦json.dumps(_t('Send'))⟧;
      button.setAttribute('aria-label', label);
      button.setAttribute('title', label);
      var use = button.querySelector('svg.icon use');
      if (use) use.setAttribute('href', stop ? '#i-stop' : '#i-arrow_upward');
    }

    form.addEventListener('submit', function(ev) {
      ev.preventDefault();
      if (activeStop) { activeStop(); return; }
      var input = form.querySelector("[name='text']");
      var button = form.querySelector("button[type='submit']");
      var text = input.value.trim();
      if (!text) return;
      var csrfToken = form.querySelector("input[name='csrf_token']").value;

      // First message of an empty thread: leave the centered hero for
      // the session layout (thread + composer pinned to the bottom).
      if (chatPage) chatPage.classList.remove('is-empty');
      appendBubble('message-bubble-user', "<span class='k'>" + ⟦json.dumps(html.escape(_t('You')))⟧ + "</span>", text);
      input.value = '';
      autoGrow();
      setSendMode(button, true);

      // The same "Thinking..." indicator as the AI panel (_AI_THINKING_HTML)
      // until the reply's first words arrive; then the reply bubble takes
      // its place, with a blinking caret while it's still streaming.
      function appendPendingLoopBubble() {
        var ul = list.querySelector('.message-list');
        if (!ul) {
          ul = document.createElement('ul');
          ul.className = 'message-list';
          list.innerHTML = '';
          list.appendChild(ul);
        }
        var thinking = document.createElement('li');
        thinking.className = 'message-row message-row-loop ai-thinking-row';
        thinking.innerHTML = ⟦json.dumps(_AI_THINKING_HTML)⟧;
        thinking.querySelector('.ai-thinking-label').textContent = ⟦json.dumps(_t('Thinking…'))⟧;
        ul.appendChild(thinking);
        scrollToBottom();
        var textEl = null;
        var caret = document.createElement('span');
        caret.className = 'ai-stream-caret';
        caret.setAttribute('aria-hidden', 'true');
        return {
          show: function(value, streaming) {
            if (!textEl) {
              thinking.remove();
              textEl = appendBubble('message-bubble-loop', "<span class='k' aria-label='LoopX'>" + ⟦json.dumps(_MESSAGE_BRAND_ICON)⟧ + "</span>", '');
            }
            textEl.textContent = value;
            if (streaming) textEl.appendChild(caret); else caret.remove();
            scrollToBottom();
          },
          // The bubble the tool chips go into; created on the first tool call.
          host: function() {
            if (!textEl) {
              thinking.remove();
              textEl = appendBubble('message-bubble-loop', "<span class='k' aria-label='LoopX'>" + ⟦json.dumps(_MESSAGE_BRAND_ICON)⟧ + "</span>", '');
            }
            return textEl.parentNode;
          }
        };
      }

      var pending = appendPendingLoopBubble();
      var reveal = window.__loopTextReveal(function(text) { pending.show(text, true); });

      var body = new URLSearchParams();
      body.set('text', text);
      body.set('csrf_token', csrfToken);
      var model = window.loopxChatModel();
      if (model) { body.set('model', model.model); body.set('model_cli', model.cli); }

      // Checked by the auto-refresh timer (see refresh_schedule_script in
      // _render_shell) so a routine 30s page reload never tears down this
      // stream mid-reply - cleared on every terminal path below (the
      // request itself failing, and the stream's own done/error events).
      window.__loopActivityChatStreaming = true;
      window.__loopChatStreaming = true;
      // A reply still streaming is saved once it finishes - after a "New
      // chat" marker set meanwhile - so it would surface in the new
      // session. Starting a new chat waits until the reply is done.
      var newChatBtn = document.querySelector('.chat-new-btn');
      if (newChatBtn) newChatBtn.disabled = true;
      function stopStreamingFlag() {
        window.__loopActivityChatStreaming = false;
        window.__loopChatStreaming = !!window.__loopPanelChatStreaming;
        if (newChatBtn) newChatBtn.disabled = false;
      }

      var aborted = false;
      var source = null;
      var activeKey = '';
      var accumulated = '';
      function postStop(key) {
        var stop = new URLSearchParams();
        stop.set('reply_key', key);
        stop.set('csrf_token', csrfToken);
        return fetch('/activity/chat/stop', { method: 'POST', body: stop }).catch(function() {});
      }
      function resetSendButton() {
        activeStop = null;
        button.disabled = false;
        setSendMode(button, false);
      }
      // The stop button: end the stream, kill the AI process on the server and
      // keep whatever was already written, marked as stopped.
      activeStop = function() {
        if (aborted) return;
        aborted = true;
        if (source) source.close();
        if (activeKey) postStop(activeKey);
        reveal.stop();
        var stopped = ⟦json.dumps(_t('(reply stopped)'))⟧;
        pending.show(accumulated ? accumulated + ' ' + stopped : stopped, false);
        resetSendButton();
        stopStreamingFlag();
      };

      function startStream(replyKey) {
        activeKey = replyKey;
        source = new EventSource('/activity/chat-stream?reply_key=' + encodeURIComponent(replyKey));
        source.addEventListener('chunk', function(ev) {
          accumulated += JSON.parse(ev.data);
          reveal.set(accumulated);
        });
        var onTool = window.__loopToolChips(pending.host, function() {
          return sessionInput ? sessionInput.value : '';
        });
        source.addEventListener('tool', function(ev) {
          try { onTool(JSON.parse(ev.data)); } catch (e) {}
        });
        source.addEventListener('done', function(ev) {
          source.close();
          // Let the paced reveal (see _TEXT_REVEAL_SCRIPT) catch up first.
          reveal.finish(function() {
            resetSendButton();
            stopStreamingFlag();
            // The reply is now persisted (see _chat_job_finish/append_message
            // on the server) - refresh so its bubble picks up markdown
            // rendering and a delete button immediately, instead of only
            // after a full page reload.
            refreshMessageList();
            refreshHistory();
            setTimeout(refreshHistory, 8000);
            setTimeout(refreshHistory, 20000);
          });
        });
        source.addEventListener('error', function(ev) {
          if (aborted) return;
          var message = ⟦json.dumps(_t('Something went wrong - try again.'))⟧;
          try { message = JSON.parse(ev.data) || message; } catch (e) {}
          reveal.stop();
          if (accumulated === '') {
            pending.show(message, false);
          } else {
            // Partial text already streamed into the bubble - a failed
            // or timed-out reply must never look like a normal, complete
            // answer that will simply vanish on the next reload (nothing
            // partial was ever saved via append_message), so this marks
            // it visibly rather than leaving the bubble unchanged.
            pending.show(accumulated + ' ' + ⟦json.dumps(_t('(reply interrupted)'))⟧, false);
          }
          resetSendButton();
          stopStreamingFlag();
          source.close();
        });
      }

      fetch('/activity/chat', { method: 'POST', body: body })
        .then(function(response) { return response.json().then(function(data) { return { ok: response.ok, data: data }; }); })
        .then(function(result) {
          if (aborted) {
            // Stopped before the server answered: stop the reply it just started.
            if (result.ok) postStop(result.data.reply_key);
            return;
          }
          if (!result.ok) {
            pending.show(result.data.error || ⟦json.dumps(_t('Something went wrong.'))⟧, false);
            resetSendButton();
            stopStreamingFlag();
            return;
          }
          // The user's own message is already persisted at this point (see
          // send_user_message inside POST /activity/chat) - refresh now so
          // it picks up its delete button and markdown rendering without
          // waiting for the whole reply to finish streaming. This redraws
          // the entire list from disk, which necessarily discards the
          // pending loop bubble above too, so a fresh one is re-appended
          // right after for the still-in-flight reply.
          if (sessionInput && result.data.session && sessionInput.value !== result.data.session) {
            sessionInput.value = result.data.session;
            // A reload or a shared link reopens this same session.
            history.replaceState(null, '', '/?session=' + encodeURIComponent(result.data.session));
          }
          refreshHistory();
          refreshMessageList().then(function() {
            if (aborted) return;
            pending = appendPendingLoopBubble();
            reveal.stop();
            reveal = window.__loopTextReveal(function(text) { pending.show(text, true); });
            startStream(result.data.reply_key);
          });
        })
        .catch(function() {
          pending.show(⟦json.dumps(_t('Something went wrong - try again.'))⟧, false);
          if (aborted) return;
          resetSendButton();
          stopStreamingFlag();
        });
    });
  });
})();
(function() {
  // Chat history drawer on the Dashboard. Deferred for the same reason as
  // the composer script: this <script> is emitted in <head>.
  document.addEventListener('DOMContentLoaded', function() {
    var drawer = document.getElementById('chat-history');
    var opener = document.querySelector('[data-chat-history-open]');
    var backdrop = document.querySelector('.chat-history-backdrop');
    if (!drawer || !opener || !backdrop) return;
    function setOpen(open) {
      drawer.hidden = !open;
      backdrop.hidden = !open;
      opener.setAttribute('aria-expanded', open ? 'true' : 'false');
      if (open) {
        var target = drawer.querySelector('.chat-history-item.is-active') || drawer.querySelector('.chat-history-item') || drawer.querySelector('[data-chat-history-close]');
        if (target) target.focus();
      } else {
        opener.focus();
      }
    }
    opener.addEventListener('click', function() { setOpen(drawer.hidden); });
    // After deleting a chat the redirect carries history=1: reopen the
    // drawer so deleting several in a row doesn't mean reopening it each
    // time, then drop the param so a reload doesn't pop it open again.
    var params = new URLSearchParams(window.location.search);
    if (params.get('history') === '1') {
      setOpen(true);
      params.delete('history');
      var query = params.toString();
      history.replaceState(null, '', window.location.pathname + (query ? '?' + query : ''));
    }
    document.querySelectorAll('[data-chat-history-close]').forEach(function(el) {
      el.addEventListener('click', function() { setOpen(false); });
    });
    document.addEventListener('keydown', function(ev) {
      if (ev.key === 'Escape' && !drawer.hidden) setOpen(false);
    });
  });
})();
(function() {
  // Chat folders in the history list (the Dashboard drawer and the AI panel
  // render the same fragment): create / rename / delete a folder and drag a
  // chat onto one. Delegated on the document because the list is swapped
  // wholesale after every change.
  var LISTS = '#chat-history-list, #ai-panel-history-list';
  var dragged = null;
  function listOf(el) { return el.closest(LISTS); }
  function reload(list) {
    var root = list.querySelector('.chat-history-root');
    var active = root ? root.getAttribute('data-active') || '' : '';
    return fetch('/activity/sessions/fragment?session=' + encodeURIComponent(active))
      .then(function(r) { return r.text(); })
      .then(function(markup) { list.innerHTML = markup; });
  }
  function post(list, url, fields) {
    var token = list.querySelector('input[name="csrf_token"]');
    var body = new URLSearchParams(fields);
    body.set('csrf_token', token ? token.value : '');
    return fetch(url, {
      method: 'POST',
      headers: { 'X-Requested-With': 'fetch', 'Content-Type': 'application/x-www-form-urlencoded' },
      body: body
    }).then(function() { return reload(list); });
  }
  function toggleForm(form, show) {
    form.hidden = !show;
    if (show) {
      var input = form.querySelector('input[type="text"]');
      if (input) { input.focus(); input.select(); }
    }
  }
  document.addEventListener('click', function(ev) {
    var add = ev.target.closest('[data-folder-new]');
    if (add) { toggleForm(add.parentNode.querySelector('.chat-folder-form'), true); return; }
    var rename = ev.target.closest('[data-folder-rename]');
    if (rename) { toggleForm(rename.closest('.chat-folder').querySelector('.chat-folder-rename'), true); return; }
    var cancel = ev.target.closest('[data-folder-cancel]');
    if (cancel) toggleForm(cancel.closest('form'), false);
  });
  document.addEventListener('keydown', function(ev) {
    if (ev.key !== 'Escape') return;
    var form = ev.target.closest && ev.target.closest('.chat-folder-form');
    if (form && !form.hidden) { ev.stopPropagation(); toggleForm(form, false); }
  }, true);
  document.addEventListener('submit', function(ev) {
    var form = ev.target.closest('form[data-history-form]');
    var list = form && listOf(form);
    if (!list) return;
    ev.preventDefault();
    var fields = {};
    new FormData(form).forEach(function(v, k) { if (k !== 'csrf_token') fields[k] = v; });
    post(list, form.getAttribute('action'), fields).catch(function() {});
  });
  // The per-chat "Move to folder" menu (the way to file a chat without a mouse).
  document.addEventListener('change', function(ev) {
    var select = ev.target.closest && ev.target.closest('[data-move-select]');
    if (select && listOf(select)) select.form.requestSubmit();
  });
  document.addEventListener('dragstart', function(ev) {
    var row = ev.target.closest && ev.target.closest('.chat-history-row[data-session-id]');
    if (!row || !listOf(row)) return;
    dragged = row;
    ev.dataTransfer.effectAllowed = 'move';
    ev.dataTransfer.setData('text/plain', row.getAttribute('data-session-id'));
    row.classList.add('is-dragging');
  });
  document.addEventListener('dragend', function() {
    if (dragged) dragged.classList.remove('is-dragging');
    dragged = null;
    document.querySelectorAll('.is-drop-target').forEach(function(el) { el.classList.remove('is-drop-target'); });
  });
  function dropZone(ev) {
    var zone = ev.target.closest && ev.target.closest('[data-folder-id]');
    return dragged && zone && listOf(zone) === listOf(dragged) ? zone : null;
  }
  document.addEventListener('dragover', function(ev) {
    var zone = dropZone(ev);
    if (!zone) return;
    ev.preventDefault();
    ev.dataTransfer.dropEffect = 'move';
    document.querySelectorAll('.is-drop-target').forEach(function(el) { if (el !== zone) el.classList.remove('is-drop-target'); });
    zone.classList.add('is-drop-target');
  });
  document.addEventListener('drop', function(ev) {
    var zone = dropZone(ev);
    if (!zone) return;
    ev.preventDefault();
    var row = dragged;
    var folder = zone.getAttribute('data-folder-id') || '';
    var list = listOf(row);
    if (row.closest('[data-folder-id]') === zone) return;
    post(list, '/activity/sessions/' + encodeURIComponent(row.getAttribute('data-session-id')) + '/move', { folder: folder }).catch(function() {});
  });
})();
(function() {
  function showFieldError(field) {
    var bubble = document.getElementById('field-error-bubble');
    if (!bubble) return;
    var text = bubble.querySelector('.field-error-bubble-text');
    if (text) text.textContent = field.validationMessage || ⟦json.dumps(_t('Please fill out this field.'))⟧;
    var rect = field.getBoundingClientRect();
    bubble.style.left = rect.left + 'px';
    bubble.style.top = (rect.bottom + 6) + 'px';
    bubble.hidden = false;
  }
  function hideFieldError() {
    var bubble = document.getElementById('field-error-bubble');
    if (bubble) bubble.hidden = true;
  }
  // Native form validation fires 'invalid' on every invalid control in one
  // submit attempt (that's what blocks submission) but only shows its
  // bubble UI for the first one. preventDefault() suppresses that native,
  // unstyled bubble; invalidBatchActive replicates "first one only" so we
  // don't flash through every invalid field's message in the same tick.
  var invalidBatchActive = false;
  document.addEventListener('invalid', function(ev) {
    ev.preventDefault();
    if (invalidBatchActive) return;
    invalidBatchActive = true;
    showFieldError(ev.target);
    ev.target.focus();
    setTimeout(function() { invalidBatchActive = false; }, 0);
  }, true);
  document.addEventListener('input', hideFieldError);
  document.addEventListener('click', function(ev) {
    if (!ev.target.closest('.field-error-bubble')) hideFieldError();
  });
  document.addEventListener('keydown', function(ev) {
    if (ev.key === 'Escape') hideFieldError();
  });
})();
(function() {
  var pendingForm = null;
  document.addEventListener('click', function(ev) {
    var trigger = ev.target.closest('[data-confirm]');
    if (trigger) {
      ev.preventDefault();
      var dialog = document.getElementById('confirm-dialog');
      if (!dialog) return;
      var messageEl = dialog.querySelector('.confirm-dialog-message');
      if (messageEl) messageEl.textContent = trigger.getAttribute('data-confirm');
      pendingForm = trigger.closest('form');
      dialog.showModal();
      return;
    }
    if (ev.target.closest('[data-confirm-cancel]')) {
      var dialog = document.getElementById('confirm-dialog');
      if (dialog) dialog.close();
      pendingForm = null;
      return;
    }
    if (ev.target.closest('[data-confirm-ok]')) {
      var dialog = document.getElementById('confirm-dialog');
      if (dialog) dialog.close();
      if (pendingForm) pendingForm.submit();
      pendingForm = null;
      return;
    }
  });
})();
(function() {
  // Any element with data-lazy-load="/some/url" starts empty (or holding a
  // loading placeholder, e.g. render_gitlab_page's spinner) and gets its
  // content fetched and swapped in after the page has already painted -
  // for a page whose real data (get_live_gitlab_state, a subprocess + real
  // GitLab API call per configured project) is too slow to block the page
  // switch on. One generic handler here rather than a per-page <script>,
  // so any future slow page can opt in with just the attribute.
  function loadLazyContent(el) {
    // Returns its promise chain (rather than fire-and-forget) so
    // lazy_refresh's timer can Promise.all() every fragment on the page and
    // know when they've all actually finished, to hide its refresh
    // indicator at the right time - see refresh_schedule_script above.
    return fetch(el.getAttribute('data-lazy-load'))
      .then(function(response) { return response.text(); })
      .then(function(html) { el.innerHTML = html; })
      .catch(function() {
        el.innerHTML = "<p class='inline-error'><svg class='icon' aria-hidden='true'><use href='#i-error'/></svg> " + ⟦json.dumps(html.escape(_t("Couldn't load this section."), quote=False))⟧ + "</p>";
      });
  }
  // Exposed globally so _render_shell's lazy_refresh auto-refresh timer
  // (see refresh_schedule_script above) can reuse this exact fetch-and-swap
  // logic to re-fetch a page's lazy-loaded fragments in place, instead of
  // reloading the whole page.
  window.__loopLoadLazyContent = loadLazyContent;
  document.addEventListener('DOMContentLoaded', function() {
    document.querySelectorAll('[data-lazy-load]').forEach(loadLazyContent);
  });
})();
(function() {
  // Reveals #topbar-page-title (see .topbar-page-title in _STYLE) once
  // the page's own <h1> has scrolled out of the main card (#main-scroll,
  // the observer's root) - otherwise scrolling down leaves the topbar
  // with no indication of which page this is at all.
  document.addEventListener('DOMContentLoaded', function() {
    var titleEl = document.getElementById('topbar-page-title');
    var topbar = document.querySelector('.topbar');
    var h1 = document.querySelector('.content-area h1');
    if (!titleEl || !topbar || !h1 || !window.IntersectionObserver) return;
    titleEl.textContent = h1.textContent.trim();
    var observer = new IntersectionObserver(function(entries) {
      entries.forEach(function(entry) {
        titleEl.classList.toggle('is-visible', !entry.isIntersecting);
      });
    }, { root: document.getElementById('main-scroll') });
    observer.observe(h1);
  });
})();
(function() {
  // Generic tab switcher: any [data-tabs] container with [data-tab-target]
  // buttons and matching [data-tab-panel] sections - one click listener
  // here covers every tab group on any page, the same "opt in with just
  // the attribute" pattern as the data-lazy-load handler above.
  document.addEventListener('click', function(ev) {
    var button = ev.target.closest('[data-tab-target]');
    if (!button) return;
    var group = button.closest('[data-tabs]');
    if (!group) return;
    var target = button.getAttribute('data-tab-target');
    group.querySelectorAll('[data-tab-target]').forEach(function(b) {
      var isActive = b === button;
      b.classList.toggle('is-active', isActive);
      b.setAttribute('aria-selected', String(isActive));
    });
    group.querySelectorAll('[data-tab-panel]').forEach(function(panel) {
      panel.hidden = panel.getAttribute('data-tab-panel') !== target;
    });
  });
})();
(function() {
  // Generic copy button: a [data-copy-target] button copies the text of the
  // element with that id (a [data-copy] button copies that attribute's value),
  // then shows its data-copied-label (translated by the
  // page) and a check for a moment. navigator.clipboard needs a secure
  // context, so plain http falls back to execCommand('copy'), as the doc
  // panel's Copy does.
  document.addEventListener('click', function(ev) {
    var button = ev.target.closest('[data-copy-target], [data-copy]');
    if (!button) return;
    var text;
    if (button.hasAttribute('data-copy')) {
      text = button.getAttribute('data-copy');
    } else {
      var source = document.getElementById(button.getAttribute('data-copy-target'));
      if (!source) return;
      text = source.textContent;
    }
    var icon = button.querySelector('use');
    var label = button.querySelector('[data-copy-label]');
    var done = function() {
      if (!button.hasAttribute('data-copy-text')) button.setAttribute('data-copy-text', label.textContent);
      icon.setAttribute('href', '#i-check');
      label.textContent = button.getAttribute('data-copied-label');
      if (window.loopxToast) window.loopxToast(button.getAttribute('data-copied-label'), true);
      clearTimeout(button.copyTimer);
      button.copyTimer = setTimeout(function() {
        icon.setAttribute('href', '#i-content_copy');
        label.textContent = button.getAttribute('data-copy-text');
      }, 1800);
    };
    if (navigator.clipboard && navigator.clipboard.writeText && window.isSecureContext) {
      navigator.clipboard.writeText(text).then(done, function() {});
    } else {
      var ta = document.createElement('textarea');
      ta.value = text;
      ta.style.position = 'fixed';
      ta.style.opacity = '0';
      document.body.appendChild(ta);
      ta.select();
      try { if (document.execCommand('copy')) done(); } catch (e) {}
      document.body.removeChild(ta);
    }
  });
})();
(function() {
  // Every .daemon-action-form is a plain `method='post'` form (no fetch/JS
  // submit interception), so saving one is a full POST-redirect-GET - a
  // fresh page load that the browser scrolls to the top of by default.
  // That's jarring for a form living far down a long page (e.g. the loop
  // settings form at the bottom of /settings) when the redirect lands
  // back on the same page. Stash the scroll offset in sessionStorage,
  // keyed by the page being submitted from, and restore it if the next
  // page load is that same page.
  var SCROLL_KEY_PREFIX = 'daemon-action-scroll:';
  document.addEventListener('submit', function(ev) {
    if (!ev.target.matches || !ev.target.matches('.daemon-action-form')) return;
    var scroller = document.getElementById('main-scroll');
    try {
      sessionStorage.setItem(SCROLL_KEY_PREFIX + location.pathname, String(scroller.scrollTop));
    } catch (e) {}
  });
  document.addEventListener('DOMContentLoaded', function() {
    var key = SCROLL_KEY_PREFIX + location.pathname;
    var saved;
    try { saved = sessionStorage.getItem(key); } catch (e) { saved = null; }
    if (saved === null) return;
    try { sessionStorage.removeItem(key); } catch (e) {}
    document.getElementById('main-scroll').scrollTo(0, parseInt(saved, 10) || 0);
  });
})();
(function() {
  // The Live GitLab per-issue tracking switch (see
  // _issue_tracking_toggle_html) is the one .daemon-action-form that must
  // NOT do a plain POST-redirect-GET - flipping it must never reload the
  // whole page (the point of the feature). Intercept its submit, POST via
  // fetch, and flip the button's own state from the JSON response (see
  // do_POST's /gitlab/issues/<alias>/<iid>/enable|disable) instead of
  // navigating anywhere. On any failure (bad CSRF, network error), the
  // switch is simply left as-is and re-enabled so the user can retry.
  document.addEventListener('submit', function(ev) {
    var form = ev.target;
    if (!form.matches || !form.matches('.issue-tracking-toggle')) return;
    ev.preventDefault();
    var button = form.querySelector('button[type="submit"]');
    var issueIid = form.getAttribute('data-issue-iid');
    if (button) button.disabled = true;
    fetch(form.getAttribute('action'), {
      method: 'POST',
      body: new URLSearchParams(new FormData(form)),
    })
      .then(function(response) { return response.json(); })
      .then(function(result) {
        if (!result.ok) throw new Error('toggle failed');
        var enabled = result.enabled;
        if (window.loopxToast) window.loopxToast(form.getAttribute(enabled ? 'data-toast-on' : 'data-toast-off'), true);
        var otherAction = enabled ? 'disable' : 'enable';
        form.setAttribute('action', form.getAttribute('action').replace(/\/(enable|disable)$/, '/' + otherAction));
        if (button) {
          button.className = 'switch ' + (enabled ? 'is-on' : 'is-off');
          button.setAttribute('aria-checked', enabled ? 'true' : 'false');
          var label = (enabled ? ⟦json.dumps(_t('Stop tracking #{iid}'))⟧ : ⟦json.dumps(_t('Track #{iid} again'))⟧).replace('{iid}', issueIid);
          button.setAttribute('aria-label', label);
          button.setAttribute('title', label);
        }
      })
      .catch(function() { if (window.loopxToast) window.loopxToast(form.getAttribute('data-toast-fail'), false); })
      .then(function() { if (button) button.disabled = false; });
  });
  // The master switch above the Tasks list: one POST flips every issue it lists,
  // then each per-issue switch on the page is brought in line without a reload.
  function setSwitch(button, enabled, label) {
    button.className = 'switch ' + (enabled ? 'is-on' : 'is-off');
    button.setAttribute('aria-checked', enabled ? 'true' : 'false');
    button.setAttribute('aria-label', label);
    button.setAttribute('title', label);
  }
  document.addEventListener('submit', function(ev) {
    var form = ev.target;
    if (!form.matches || !form.matches('.issue-tracking-all')) return;
    ev.preventDefault();
    var button = form.querySelector('button[type="submit"]');
    if (button) button.disabled = true;
    fetch(form.getAttribute('action'), {
      method: 'POST',
      body: new URLSearchParams(new FormData(form)),
    })
      .then(function(response) { return response.json(); })
      .then(function(result) {
        if (!result.ok) throw new Error('toggle failed');
        var enabled = result.enabled;
        if (window.loopxToast) window.loopxToast(form.getAttribute(enabled ? 'data-toast-on' : 'data-toast-off'), true);
        form.setAttribute('action', form.getAttribute('action').replace(/\/(enable|disable)$/, '/' + (enabled ? 'disable' : 'enable')));
        if (button) setSwitch(button, enabled, form.getAttribute(enabled ? 'data-label-on' : 'data-label-off'));
        var perIssue = ⟦json.dumps(_t('Stop tracking #{iid}'))⟧, perIssueOff = ⟦json.dumps(_t('Track #{iid} again'))⟧;
        document.querySelectorAll('.issue-tracking-toggle').forEach(function(f) {
          var b = f.querySelector('button[type="submit"]');
          var iid = f.getAttribute('data-issue-iid');
          f.setAttribute('action', f.getAttribute('action').replace(/\/(enable|disable)$/, '/' + (enabled ? 'disable' : 'enable')));
          if (b) setSwitch(b, enabled, (enabled ? perIssue : perIssueOff).replace('{iid}', iid));
        });
      })
      .catch(function() { if (window.loopxToast) window.loopxToast(form.getAttribute('data-toast-fail'), false); })
      .then(function() { if (button) button.disabled = false; });
  });
})();
(function() {
  // Project cards (Settings -> Projects). A card form marked data-ajax-card (Project settings,
  // Custom instructions) saves in place: it posts with fetch, shows the server's message as
  // a toast, then swaps in the card's fresh markup with the same sections open - no reload,
  // nothing folds. A [data-pick-folder] button opens a folder picker that fills the card's
  // checkout, repository and branch.
  var cardFailed = ⟦json.dumps(_t('Could not save'))⟧;
  var T = {
    title: ⟦json.dumps(_t('Choose a folder'))⟧, use: ⟦json.dumps(_t('Use this folder'))⟧,
    up: ⟦json.dumps(_t('Up one level'))⟧, cancel: ⟦json.dumps(_t('Cancel'))⟧,
    loading: ⟦json.dumps(_t('Loading…'))⟧, none: ⟦json.dumps(_t('No folders here'))⟧,
    failed: ⟦json.dumps(_t('Could not read this folder'))⟧, choose: ⟦json.dumps(_t('Choose'))⟧,
    favorites: ⟦json.dumps(_t('Favorites'))⟧, filter: ⟦json.dumps(_t('Filter'))⟧, git: ⟦json.dumps(_t('Git repository'))⟧
  };
  function toast(message, ok) { if (window.loopxToast && message) window.loopxToast(message, ok); }
  function post(url, data) {
    return fetch(url, { method: 'POST', headers: { 'X-Requested-With': 'fetch' }, body: new URLSearchParams(data) })
      .then(function(r) { return r.json(); });
  }
  function refreshCard(card) {
    var alias = card.getAttribute('data-alias');
    var open = [];
    card.querySelectorAll('details.proj-section').forEach(function(d, i) { if (d.open) open.push(i); });
    return fetch('/settings/fragment', { cache: 'no-store', credentials: 'same-origin' })
      .then(function(r) { return r.text(); })
      .then(function(html) {
        var doc = new DOMParser().parseFromString(html, 'text/html');
        var fresh = null;
        doc.querySelectorAll('li.proj-card').forEach(function(li) {
          if (!fresh && li.getAttribute('data-alias') === alias) fresh = li;
        });
        if (!fresh) return;
        fresh.querySelectorAll('details.proj-section').forEach(function(d, i) { if (open.indexOf(i) >= 0) d.open = true; });
        card.replaceWith(document.importNode(fresh, true));
      });
  }
  document.addEventListener('submit', function(ev) {
    var form = ev.target;
    if (!form.matches || !form.matches('form[data-ajax-card]')) return;
    ev.preventDefault();
    var button = form.querySelector('button[type="submit"]');
    var card = form.closest('.proj-card');
    if (button) button.disabled = true;
    post(form.getAttribute('action'), new FormData(form))
      .then(function(res) {
        toast(res.message, !!res.ok);
        if (res.ok && card) return refreshCard(card);
      })
      .catch(function() { toast(cardFailed, false); })
      .then(function() { if (button) button.disabled = false; });
  });

  // The folder picker: a Finder-style sheet. Favorites on the left, a path bar and filter on
  // top, folders in the middle (click selects, double-click opens, Enter opens), Choose at
  // the bottom picks the selected folder, or the open one when none is selected.
  var picker = null, pickerForm = null, cur = '', sel = '', dirs = [];
  var ICONS = {
    folder: '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>',
    home: '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8"/><path d="M3 10a2 2 0 0 1 .71-1.53l7-6a2 2 0 0 1 2.58 0l7 6A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>',
    git: '<svg viewBox="0 0 24 24" aria-hidden="true"><line x1="6" x2="6" y1="3" y2="15"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M18 9a9 9 0 0 1-9 9"/></svg>',
    chev: '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="m9 18 6-6-6-6"/></svg>',
    up: '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="m18 15-6-6-6 6"/></svg>'
  };
  function el(tag, cls, text) {
    var e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text) e.textContent = text;
    return e;
  }
  function glyph(name, cls) { var s = el('span', 'fp-ico ' + (cls || '')); s.innerHTML = ICONS[name]; return s; }
  function csrf() {
    var i = pickerForm && pickerForm.querySelector('input[name="csrf_token"]');
    return i ? i.value : '';
  }
  function ensurePicker() {
    if (picker) return picker;
    picker = el('dialog', 'folder-picker');
    picker.innerHTML =
      '<div class="fp-inner">' +
      '<header class="fp-bar"><button type="button" class="fp-back"></button><nav class="fp-crumbs"></nav>' +
      '<input type="search" class="fp-filter" autocomplete="off" spellcheck="false"></header>' +
      '<div class="fp-main"><aside class="fp-side"><div class="fp-side-title"></div><ul class="fp-places"></ul></aside>' +
      '<ul class="fp-list" role="listbox" tabindex="0"></ul></div>' +
      '<footer class="fp-foot"><span class="fp-sel"></span><button type="button" class="btn btn-neutral fp-cancel"></button>' +
      '<button type="button" class="btn btn-neutral fp-use"></button></footer></div>';
    document.body.appendChild(picker);
    var back = picker.querySelector('.fp-back');
    back.setAttribute('aria-label', T.up); back.title = T.up; back.appendChild(glyph('up'));
    picker.querySelector('.fp-filter').placeholder = T.filter;
    picker.querySelector('.fp-side-title').textContent = T.favorites;
    picker.querySelector('.fp-cancel').textContent = T.cancel;
    picker.querySelector('.fp-use').textContent = T.choose;
    back.addEventListener('click', function() { if (back.__parent) load(back.__parent); });
    picker.querySelector('.fp-cancel').addEventListener('click', function() { picker.close(); });
    picker.querySelector('.fp-use').addEventListener('click', function() { useFolder(sel || cur); });
    picker.querySelector('.fp-filter').addEventListener('input', renderList);
    picker.addEventListener('click', function(e) { if (e.target === picker) picker.close(); });
    picker.addEventListener('keydown', function(e) {
      var list = picker.querySelector('.fp-list');
      if (e.target.matches && e.target.matches('.fp-filter') && e.key !== 'ArrowDown' && e.key !== 'Enter') return;
      var rows = Array.prototype.slice.call(list.querySelectorAll('.fp-row'));
      var at = rows.findIndex(function(r) { return r.getAttribute('data-path') === sel; });
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        var next = rows[Math.max(0, Math.min(rows.length - 1, at + (e.key === 'ArrowDown' ? 1 : -1)))];
        if (next) { select(next.getAttribute('data-path')); next.scrollIntoView({ block: 'nearest' }); }
      } else if (e.key === 'Enter' && sel) { e.preventDefault(); load(sel); }
      else if (e.key === 'Backspace' && !(e.target.matches && e.target.matches('.fp-filter')) && back.__parent) { e.preventDefault(); load(back.__parent); }
    });
    return picker;
  }
  function select(path) {
    sel = path;
    picker.querySelectorAll('.fp-row').forEach(function(r) { r.classList.toggle('is-selected', r.getAttribute('data-path') === path); });
    picker.querySelector('.fp-sel').textContent = '\u200e' + (path || cur);
  }
  function renderCrumbs() {
    var nav = picker.querySelector('.fp-crumbs');
    nav.innerHTML = '';
    var parts = cur.split('/').filter(Boolean), acc = '';
    var root = el('button', 'fp-crumb', '/'); root.type = 'button';
    root.addEventListener('click', function() { load('/'); });
    nav.appendChild(root);
    parts.forEach(function(part, i) {
      acc += '/' + part;
      var here = acc;
      nav.appendChild(glyph('chev', 'fp-sep'));
      var b = el('button', 'fp-crumb' + (i === parts.length - 1 ? ' is-last' : ''), part); b.type = 'button';
      b.addEventListener('click', function() { load(here); });
      nav.appendChild(b);
    });
    nav.scrollLeft = nav.scrollWidth;
  }
  function renderList() {
    var list = picker.querySelector('.fp-list');
    var q = picker.querySelector('.fp-filter').value.trim().toLowerCase();
    list.innerHTML = '';
    var shown = dirs.filter(function(d) { return !q || d.name.toLowerCase().indexOf(q) >= 0; });
    if (!shown.length) list.appendChild(el('li', 'fp-note', T.none));
    shown.forEach(function(d) {
      var li = el('li', 'fp-row' + (d.path === sel ? ' is-selected' : ''));
      li.setAttribute('role', 'option'); li.setAttribute('data-path', d.path);
      li.appendChild(glyph('folder', 'fp-folder'));
      li.appendChild(el('span', 'fp-name', d.name));
      if (d.git) { var g = el('span', 'fp-badge'); g.appendChild(glyph('git')); g.appendChild(document.createTextNode(T.git)); li.appendChild(g); }
      li.appendChild(glyph('chev', 'fp-go'));
      li.addEventListener('click', function() { select(d.path); });
      li.addEventListener('dblclick', function() { load(d.path); });
      list.appendChild(li);
    });
  }
  function load(path) {
    var list = picker.querySelector('.fp-list');
    list.innerHTML = '';
    list.appendChild(el('li', 'fp-note', T.loading));
    post('/settings/folders', { csrf_token: csrf(), path: path })
      .then(function(res) {
        cur = res.path; sel = ''; dirs = res.dirs;
        picker.querySelector('.fp-filter').value = '';
        var back = picker.querySelector('.fp-back');
        back.__parent = res.parent || ''; back.disabled = !res.parent;
        var places = picker.querySelector('.fp-places');
        places.innerHTML = '';
        res.places.forEach(function(p) {
          var li = el('li');
          var b = el('button', 'fp-place' + (p.path === cur ? ' is-active' : '')); b.type = 'button';
          b.appendChild(glyph(p.kind === 'home' ? 'home' : 'folder'));
          b.appendChild(el('span', '', p.name));
          b.addEventListener('click', function() { load(p.path); });
          li.appendChild(b); places.appendChild(li);
        });
        renderCrumbs(); renderList(); select('');
        list.scrollTop = 0;
      })
      .catch(function() { list.innerHTML = ''; list.appendChild(el('li', 'fp-note', T.failed)); });
  }
  function fill(form, name, value) {
    var input = form.querySelector('[name="' + name + '"]');
    if (!input || !value || input.type === 'hidden') return;
    input.value = value;
    input.dispatchEvent(new Event('input', { bubbles: true }));
  }
  function useFolder(path) {
    var form = pickerForm;
    post('/settings/folder-info', { csrf_token: csrf(), path: path })
      .then(function(res) {
        if (!res.ok) { toast(res.message, false); return; }
        fill(form, 'local_path', res.path);
        fill(form, 'project_id', res.repo);
        fill(form, 'repo', res.repo);
        fill(form, 'target_branch', res.branch);
        // A new project's alias starts as the folder's name (only while it is still empty).
        var alias = form.querySelector('input[name="alias"][type="text"]');
        if (alias && !alias.value) fill(form, 'alias', res.path.split('/').filter(Boolean).pop().replace(/[^A-Za-z0-9._-]+/g, '-'));
        // The "no origin remote" note is about a repository field; a form without one (the
        // Showcase screenshots folder) has nothing to explain.
        if (res.message && form.querySelector('[name="repo"]')) toast(res.message, false);
        picker.close();
      })
      .catch(function() { toast(T.failed, false); });
  }
  document.addEventListener('click', function(ev) {
    var btn = ev.target.closest && ev.target.closest('[data-pick-folder]');
    if (!btn) return;
    ev.preventDefault();
    pickerForm = btn.closest('form');
    var current = pickerForm.querySelector('input[name="local_path"]');
    ensurePicker();
    picker.showModal();
    load(current ? current.value.trim() : '');
    picker.querySelector('.fp-list').focus();
  });
})();
</script>
</head>
<body>
<svg width="0" height="0" style="position:absolute" aria-hidden="true" focusable="false">⟦icon_sprite⟧</svg>

<div class="app-bg" aria-hidden="true"></div>

<div class="field-error-bubble" id="field-error-bubble" hidden>
<svg class='icon' aria-hidden='true'><use href='#i-error'/></svg>
<span class="field-error-bubble-text"></span>
</div>

<dialog class="confirm-dialog" id="confirm-dialog">
<div class="confirm-dialog-icon"><svg class='icon' aria-hidden='true'><use href='#i-error'/></svg></div>
<p class="confirm-dialog-message"></p>
<div class="confirm-dialog-actions">
<button type="button" class="btn btn-neutral" data-confirm-cancel>⟦html.escape(_t('Cancel'))⟧</button>
<button type="button" class="btn btn-warning" data-confirm-ok>⟦html.escape(_t('Confirm'))⟧</button>
</div>
</dialog>

<aside class="sidebar">
⟦_sidebar_html(active_page)⟧
</aside>

<main class="content-area">
<div class="topbar">
<div class="topbar-progress-bar⟦' is-active' if 'md-spinner' in status_badge_html else ''⟧"></div>
<div class="topbar-lead">
<span class="topbar-page-title" id="topbar-page-title"></span>
⟦agents_pill_html⟧
</div>
<div class="header-right">
⟦update_chip_html⟧
⟦ai_trigger_html⟧
⟦lang_switch_html⟧
</div>
</div>
<div class="main-scroll" id="main-scroll">
<div class="wrap">
⟦update_banner_html⟧
⟦body_html⟧
</div>
</div>
<footer class="status-bar"><div id="status-usage">⟦ai_cli_badge_html⟧</div>⟦refresh_html⟧</footer>
<script>
(function() {
  var slot = document.getElementById('status-usage');
  function load() {
    fetch('/ai-cli/usage/bar')
      .then(function(r) { return r.ok ? r.text() : Promise.reject(r.status); })
      .then(function(html) { slot.innerHTML = html; })
      .catch(function() {});
  }
  slot.addEventListener('click', function(ev) {
    var button = ev.target.closest('[data-status-refresh]');
    if (!button) return;
    button.setAttribute('aria-busy', 'true');
    load();
  });
  load();
  setInterval(load, 300000);
})();
</script>
</main>

⟦_ai_panel_html(active_page)⟧
⟦search_dialog_html⟧
<script>⟦ai_panel_script⟧</script>
<script>⟦flash_toast_script⟧</script>
<script>
(function() {
  // Dictation for every chat box: a [data-voice-input] button records the microphone while a
  // live waveform covers the box, then puts the transcript into the textarea to check.
  var MAX_MS = 120000, BAR = 3, GAP = 2, STEP_MS = 45;
  var T = {
    dictate: ⟦json.dumps(_t('Dictate'))⟧,
    listening: ⟦json.dumps(_t('Listening…'))⟧,
    transcribing: ⟦json.dumps(_t('Transcribing…'))⟧,
    cancel: ⟦json.dumps(_t('Cancel'))⟧,
    done: ⟦json.dumps(_t('Stop and transcribe'))⟧,
    denied: ⟦json.dumps(_t('Microphone access was denied. Allow it in System Settings > Privacy & Security > Microphone.'))⟧,
    unsupported: ⟦json.dumps(_t("This browser can't record audio."))⟧,
    failed: ⟦json.dumps(_t("Couldn't transcribe the recording."))⟧
  };
  var active = null;
  function toast(message) { if (window.loopxToast) window.loopxToast(message, false); }
  function pickType() {
    var types = ['audio/webm;codecs=opus', 'audio/webm', 'audio/mp4', 'audio/ogg;codecs=opus'];
    if (!MediaRecorder.isTypeSupported) return '';
    for (var i = 0; i < types.length; i++) if (MediaRecorder.isTypeSupported(types[i])) return types[i];
    return '';
  }
  function clock(ms) {
    var s = Math.floor(ms / 1000);
    return Math.floor(s / 60) + ':' + ('0' + (s % 60)).slice(-2);
  }
  function overlay(form) {
    var el = document.createElement('div');
    el.className = 'voice-wave';
    el.setAttribute('role', 'status');
    el.innerHTML =
      "<button type='button' class='voice-wave-btn' data-voice-cancel><svg class='icon' aria-hidden='true'><use href='#i-close'/></svg></button>" +
      "<canvas class='voice-wave-canvas' aria-hidden='true'></canvas>" +
      "<span class='voice-wave-label'><span class='md-spinner md-spinner-sm' aria-hidden='true'></span><span data-voice-text></span></span>" +
      "<button type='button' class='voice-wave-btn voice-wave-done' data-voice-done><svg class='icon' aria-hidden='true'><use href='#i-check'/></svg></button>";
    el.querySelector('[data-voice-cancel]').setAttribute('aria-label', T.cancel);
    el.querySelector('[data-voice-cancel]').title = T.cancel;
    el.querySelector('[data-voice-done]').setAttribute('aria-label', T.done);
    el.querySelector('[data-voice-done]').title = T.done;
    form.classList.add('is-dictating');
    form.appendChild(el);
    return el;
  }
  function draw(session) {
    var canvas = session.canvas, ctx = canvas.getContext('2d');
    var dpr = window.devicePixelRatio || 1;
    var w = canvas.clientWidth, h = canvas.clientHeight;
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr); canvas.height = Math.round(h * dpr);
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    ctx.fillStyle = session.color;
    var bars = Math.floor(w / (BAR + GAP)), levels = session.levels;
    for (var i = 0; i < bars; i++) {
      var level = levels[levels.length - bars + i] || 0;
      var bh = Math.max(2, Math.min(h, level * h * 1.6));
      var x = i * (BAR + GAP), y = (h - bh) / 2;
      ctx.globalAlpha = 0.35 + 0.65 * Math.min(1, i / (bars * 0.25));
      ctx.beginPath();
      if (ctx.roundRect) ctx.roundRect(x, y, BAR, bh, BAR / 2); else ctx.rect(x, y, BAR, bh);
      ctx.fill();
    }
  }
  function tick(session) {
    if (session.state !== 'recording') return;
    var now = performance.now();
    if (now - session.lastStep >= STEP_MS) {
      session.lastStep = now;
      var data = session.samples;
      session.analyser.getByteTimeDomainData(data);
      var sum = 0;
      for (var i = 0; i < data.length; i++) { var v = (data[i] - 128) / 128; sum += v * v; }
      session.levels.push(Math.min(1, Math.sqrt(sum / data.length) * 3.2));
      if (session.levels.length > 600) session.levels.splice(0, session.levels.length - 600);
      session.text.textContent = clock(now - session.started);
    }
    draw(session);
    session.frame = requestAnimationFrame(function() { tick(session); });
  }
  function setLabel(session, state) {
    session.state = state;
    session.wave.classList.toggle('is-busy', state === 'busy');
    session.text.textContent = state === 'busy' ? T.transcribing : clock(0);
    session.wave.setAttribute('aria-label', state === 'busy' ? T.transcribing : T.listening);
  }
  function close(session) {
    cancelAnimationFrame(session.frame);
    clearTimeout(session.timer);
    if (session.audio) session.audio.close().catch(function() {});
    session.stream.getTracks().forEach(function(t) { t.stop(); });
    session.form.classList.remove('is-dictating');
    session.wave.classList.add('is-closing');
    setTimeout(function() { session.wave.remove(); }, 200);
    session.btn.setAttribute('aria-pressed', 'false');
    if (active === session) active = null;
  }
  function insert(session, text) {
    var input = session.form.querySelector('textarea');
    if (!input) return;
    var before = input.value;
    input.value = before && !/\s$/.test(before) ? before + ' ' + text : before + text;
    input.dispatchEvent(new Event('input', { bubbles: true }));
    input.focus();
    input.setSelectionRange(input.value.length, input.value.length);
  }
  function upload(session, blob) {
    setLabel(session, 'busy');
    draw(session);
    session.abort = window.AbortController ? new AbortController() : null;
    fetch('/api/voice/transcribe', {
      method: 'POST', headers: { 'Content-Type': blob.type || 'audio/webm' }, body: blob,
      signal: session.abort ? session.abort.signal : undefined
    })
      .then(function(r) { return r.json().then(function(d) { return { ok: r.ok, data: d }; }); })
      .then(function(res) {
        if (session.cancelled) return;
        close(session);
        if (res.ok && res.data.text) insert(session, res.data.text);
        else toast(res.data.error || T.failed);
      })
      .catch(function() {
        if (session.cancelled) return;
        close(session);
        toast(T.failed);
      });
  }
  function finish(session, cancel) {
    if (cancel) {
      session.cancelled = true;
      if (session.abort) session.abort.abort();
      if (session.recorder.state !== 'inactive') session.recorder.stop();
      close(session);
      session.form.querySelector('textarea').focus();
      return;
    }
    if (session.state === 'recording' && session.recorder.state !== 'inactive') session.recorder.stop();
  }
  function start(btn) {
    if (!window.MediaRecorder || !navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) { toast(T.unsupported); return; }
    var form = btn.closest('form');
    if (!form) return;
    navigator.mediaDevices.getUserMedia({ audio: true }).then(function(stream) {
      var type = pickType();
      var recorder = type ? new MediaRecorder(stream, { mimeType: type }) : new MediaRecorder(stream);
      var wave = overlay(form);
      var session = {
        btn: btn, form: form, stream: stream, recorder: recorder, wave: wave, chunks: [],
        canvas: wave.querySelector('canvas'), text: wave.querySelector('[data-voice-text]'),
        levels: [], started: performance.now(), lastStep: 0, cancelled: false,
        color: getComputedStyle(wave).getPropertyValue('--voice-wave-color').trim() || '#0A84FF'
      };
      var Ctx = window.AudioContext || window.webkitAudioContext;
      session.audio = new Ctx();
      session.analyser = session.audio.createAnalyser();
      session.analyser.fftSize = 1024;
      session.samples = new Uint8Array(session.analyser.fftSize);
      session.audio.createMediaStreamSource(stream).connect(session.analyser);
      active = session;
      wave.querySelector('[data-voice-cancel]').addEventListener('click', function() { finish(session, true); });
      wave.querySelector('[data-voice-done]').addEventListener('click', function() { finish(session, false); });
      recorder.ondataavailable = function(ev) { if (ev.data && ev.data.size) session.chunks.push(ev.data); };
      recorder.onstop = function() {
        if (session.cancelled) return;
        if (!session.chunks.length) { close(session); return; }
        cancelAnimationFrame(session.frame);
        session.stream.getTracks().forEach(function(t) { t.stop(); });
        upload(session, new Blob(session.chunks, { type: recorder.mimeType || type || 'audio/webm' }));
      };
      recorder.start();
      session.timer = setTimeout(function() { finish(session, false); }, MAX_MS);
      btn.setAttribute('aria-pressed', 'true');
      setLabel(session, 'recording');
      tick(session);
      wave.querySelector('[data-voice-done]').focus();
    }, function() { toast(T.denied); });
  }
  document.addEventListener('click', function(ev) {
    var btn = ev.target.closest && ev.target.closest('[data-voice-input]');
    if (!btn) return;
    ev.preventDefault();
    if (active) { finish(active, false); return; }
    start(btn);
  });
  document.addEventListener('keydown', function(ev) {
    if (ev.key === 'Escape' && active) { ev.preventDefault(); ev.stopPropagation(); finish(active, true); }
  }, true);
})();
</script>

<div class="nav-flyout" id="nav-flyout" hidden><div class="nav-flyout-title" id="nav-flyout-title"></div><nav class="sidebar-nav nav-list" aria-labelledby="nav-flyout-title"></nav></div>
<script>
(function() {
  // Progress pill in the topbar: what a running loop is doing, else how many
  // loops run and wait (see pages/queue.rs). Kept current while the tab is visible.
  var pill = document.getElementById('queue-pill');
  if (!pill) return;
  function refresh() {
    if (document.hidden) return;
    fetch('/queue/pill').then(function(r) { return r.json(); }).then(function(d) {
      pill.className = 'topbar-agents ' + d.class + (location.pathname === '/tasks' ? ' is-active' : '');
      pill.innerHTML = d.icon + '<span></span>';
      pill.lastChild.textContent = d.label;
      pill.title = d.title || d.label;
      pill.hidden = !!d.hidden;
    }).catch(function() {});
  }
  setInterval(refresh, 3000);
})();
</script>
<script>
(function() {
  // Needs-you bell in the topbar: how many things wait on the user (see
  // pages/needs_you.rs). Kept current while the tab is visible.
  var bell = document.getElementById('needs-you-bell');
  if (!bell) return;
  function refresh() {
    if (document.hidden) return;
    fetch('/needs-you/count').then(function(r) { return r.json(); }).then(function(d) {
      var badge = bell.querySelector('.needs-you-count');
      if (!d.count) { if (badge) badge.remove(); return; }
      if (!badge) { badge = document.createElement('span'); badge.className = 'needs-you-count'; bell.appendChild(badge); }
      badge.textContent = d.count > 9 ? '9+' : String(d.count);
    }).catch(function() {});
  }
  setInterval(refresh, 5000);
})();
</script>
<script>
(function() {
  // Topbar language switcher - see lang_switch_html and .lang-switch.
  var root = document.getElementById('lang-switch');
  if (!root) return;
  var trigger = root.querySelector('.lang-switch-trigger');
  var menu = root.querySelector('.lang-switch-menu');
  var options = Array.prototype.slice.call(menu.querySelectorAll('.lang-switch-option'));
  function setOpen(open) {
    menu.hidden = !open;
    root.classList.toggle('is-open', open);
    trigger.setAttribute('aria-expanded', open ? 'true' : 'false');
    if (open) {
      var current = menu.querySelector("[aria-checked='true']") || options[0];
      current.focus();
    }
  }
  trigger.addEventListener('click', function(event) {
    event.stopPropagation();
    setOpen(menu.hidden);
  });
  options.forEach(function(option, index) {
    option.addEventListener('click', function() {
      document.cookie = '⟦i18n.COOKIE_NAME⟧=' + option.getAttribute('data-lang') + '; path=/; max-age=31536000; samesite=lax';
      // replace(), not reload(): reload() is reserved as the marker for the
      // auto-refresh timer (see test_render_shell_omits_auto_refresh_by_default).
      location.replace(location.href);
    });
    option.addEventListener('keydown', function(event) {
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
        event.preventDefault();
        var step = event.key === 'ArrowDown' ? 1 : -1;
        options[(index + step + options.length) % options.length].focus();
      }
    });
  });
  document.addEventListener('click', function(event) {
    if (!menu.hidden && !root.contains(event.target)) setOpen(false);
  });
  document.addEventListener('keydown', function(event) {
    if (event.key === 'Escape' && !menu.hidden) { setOpen(false); trigger.focus(); }
  });
})();
</script>
<script>
(function() {
  // While the sidebar is the icon rail its list is hidden, so each view shows its
  // name and list beside its icon: on hover, on keyboard focus (Right goes in,
  // Left or Escape comes back) and on the first tap. The rail hides the labels
  // from sight only, so a link keeps its name, number and dot for screen readers.
  var box = document.getElementById('nav-flyout');
  var title = document.getElementById('nav-flyout-title');
  var list = box.querySelector('.nav-list');
  var narrow = window.matchMedia('(max-width: 720px)');
  var links = Array.prototype.slice.call(document.querySelectorAll('.nav-views a, .nav-foot a'));
  var lists = {};
  var open = null, timer = 0, tapped = null, returning = false;
  function isRail() { return document.documentElement.classList.contains('collapsed') || narrow.matches; }
  function place() {
    var rect = open.getBoundingClientRect();
    box.style.left = (rect.right + 10) + 'px';
    box.style.top = Math.max(8, Math.min(rect.top - 7, window.innerHeight - box.offsetHeight - 8)) + 'px';
  }
  function fill(html) {
    if (list.innerHTML !== html) list.innerHTML = html;
    place();
  }
  function show(link) {
    clearTimeout(timer);
    if (!isRail() || open === link) return;
    hide();
    open = link;
    link.classList.add('is-open');
    link.setAttribute('aria-expanded', 'true');
    title.textContent = link.dataset.name;
    box.hidden = false;
    // The open view's list is on the page, kept current there.
    if (link.classList.contains('active')) { fill(document.getElementById('nav-list').innerHTML); return; }
    var href = link.getAttribute('href');
    fill(lists[href] || '');
    fetch('/nav/list?of=' + encodeURIComponent(href))
      .then(function(r) { return r.ok ? r.text() : Promise.reject(r.status); })
      .then(function(html) {
        lists[href] = html;
        if (open === link && !list.contains(document.activeElement)) fill(html);
      })
      .catch(function() {});
  }
  function hide() {
    clearTimeout(timer);
    if (!open) return;
    open.classList.remove('is-open');
    open.removeAttribute('aria-expanded');
    open = null;
    box.hidden = true;
  }
  // A moment's grace, to cross the gap or another icon on the way to the list.
  function later(fn) { clearTimeout(timer); timer = setTimeout(fn, 180); }
  function back() {
    var link = open;
    hide();
    returning = true;
    link.focus();
    returning = false;
  }
  function isMouse(ev) { return ev.pointerType !== 'touch'; }
  links.forEach(function(link) {
    link.dataset.name = link.getAttribute('title');
    link.removeAttribute('title');
    link.addEventListener('pointerenter', function(ev) {
      if (!isMouse(ev)) return;
      if (open && open !== link) later(function() { show(link); }); else show(link);
    });
    link.addEventListener('pointerleave', function(ev) { if (isMouse(ev)) later(hide); });
    link.addEventListener('focus', function() { if (!returning && link.matches(':focus-visible')) show(link); });
    link.addEventListener('pointerdown', function(ev) { tapped = isMouse(ev) || open === link ? null : link; });
    link.addEventListener('click', function(ev) {
      if (tapped === link && isRail()) { ev.preventDefault(); show(link); }
      tapped = null;
    });
    link.addEventListener('keydown', function(ev) {
      if (ev.key !== 'ArrowRight' || !isRail()) return;
      ev.preventDefault();
      show(link);
      var first = list.querySelector('a.active') || list.querySelector('a');
      if (first) first.focus();
    });
  });
  box.addEventListener('pointerenter', function() { clearTimeout(timer); });
  box.addEventListener('pointerleave', function(ev) { if (isMouse(ev)) later(hide); });
  box.addEventListener('keydown', function(ev) {
    var step = { ArrowDown: 1, ArrowUp: -1 }[ev.key];
    if (ev.key === 'ArrowLeft') { ev.preventDefault(); back(); }
    if (!step) return;
    ev.preventDefault();
    var all = Array.prototype.slice.call(list.querySelectorAll('a'));
    all[(all.indexOf(document.activeElement) + step + all.length) % all.length].focus();
  });
  document.addEventListener('keydown', function(ev) {
    if (ev.key !== 'Escape' || !open) return;
    if (box.contains(document.activeElement)) back(); else hide();
  });
  document.addEventListener('focusin', function(ev) {
    if (open && ev.target !== open && !box.contains(ev.target)) hide();
  });
  document.addEventListener('pointerdown', function(ev) {
    if (open && !open.contains(ev.target) && !box.contains(ev.target)) hide();
  });
  window.addEventListener('resize', hide);
  var toggle = document.querySelector('.sidebar-toggle');
  if (toggle) toggle.addEventListener('click', hide);
})();
</script>

</body>
</html>
