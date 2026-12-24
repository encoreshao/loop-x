
<div class="page-title">
<h1>⟦html.escape(_t('Automation Runs'))⟧</h1>
<p class="subtitle">⟦html.escape(_t('Every recorded LoopRuntime run, most recent first.'))⟧</p>
</div>

⟦_loop_runs_overview_html(summary)⟧

<div class="grid">
<section class="card">
<div class="section-header">⟦_SECTION_ICON_LOOP_RUNS⟧<h2>⟦html.escape(_t('Runs'))⟧</h2></div>
⟦''.join(rows)⟧
</section>
⟦_incomplete_runs_html()⟧
</div>
