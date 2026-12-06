import type { KeyboardEvent } from "react";

/** Keep native select-all inside the dialog’s read-only text region. */
export function selectText(event: KeyboardEvent<HTMLElement>, region: HTMLElement | null) {
  if (!(event.ctrlKey || event.metaKey) || event.altKey || event.key.toLowerCase() !== "a") return;
  if (!region) return;
  if (event.target instanceof HTMLElement) {
    if (event.target.closest('textarea, [contenteditable]:not([contenteditable="false"])')) return;
    const control = event.target.closest('select, input[type="checkbox"], input[type="radio"], button:not([data-autofocus])');
    if (control && region.contains(control)) return;
    const input = event.target.closest("input");
    if (input && ["text", "search", "url", "tel", "email", "password", "number"].includes(input.type)) return;
  }
  event.preventDefault();
  event.stopPropagation();
  const range = document.createRange();
  range.selectNodeContents(region);
  const selection = window.getSelection();
  selection?.removeAllRanges();
  selection?.addRange(range);
}
