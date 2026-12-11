if (document.documentElement.classList.contains('ai-panel-open') || document.querySelector('[data-hold-refresh]')) { __loopScheduleRefresh(); return; }
      location.reload();