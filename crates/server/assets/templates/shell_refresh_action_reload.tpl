if (document.documentElement.classList.contains('ai-panel-open') || document.querySelector('[data-hold-refresh][open]')) { __loopScheduleRefresh(); return; }
      location.reload();