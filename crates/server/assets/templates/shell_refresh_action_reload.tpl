if (document.documentElement.classList.contains('ai-panel-open') || document.querySelector('[data-hold-refresh], #search-dialog[open]')) { __loopScheduleRefresh(); return; }
      location.reload();