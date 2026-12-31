// The Office view's run notifications. The cards themselves are the dashboard's shared toast
// (`window.loopxToast`, defined by the page shell: same look, same bottom-left stack), so a
// loop's card is just a toast keyed by the loop. Started, step and done cards fade away after
// `ttlMs`; failures and approvals stay until dismissed.

/// `createToasts(root, strings, {max, ttlMs, onOpen})` returns `{push, dismissPassing, clear, items, dispose}`.
export function createToasts(_root, _strings = {}, { max = 10, ttlMs = 12000, onOpen } = {}) {
  const toast = () => window.loopxToast;
  const keys = new Set();
  return {
    push({ loop, kind, text }) {
      keys.add(loop);
      toast()(text, { kind, key: loop, ttlMs, max, onOpen });
    },
    /// Clears the notices that would fade by themselves. A loop with a failure or an approval on
    /// screen keeps its cards: those stay until the user dismisses them.
    dismissPassing() {
      const kept = new Set(toast().items().filter((t) => t.kind === "failed" || t.kind === "waiting").map((t) => t.key));
      for (const k of keys) if (!kept.has(k)) toast().clear(k);
    },
    /// Takes the notice about `key` away: it is no longer true.
    clear(key) {
      if (keys.delete(key)) toast().clear(key);
    },
    /// What is on screen, oldest first: `[{loop, kind, text}]`.
    items: () => toast().items().map((t) => ({ loop: t.key, kind: t.kind, text: t.text })),
    dispose() {
      for (const k of keys) toast().clear(k);
      keys.clear();
    },
  };
}
