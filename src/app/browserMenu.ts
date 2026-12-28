/** Leave native editing commands available and let custom menus handle the event first. */
export function suppressBrowserMenu(event: MouseEvent) {
  const target = event.target;
  if (target instanceof HTMLInputElement && ["text", "search", "url", "tel", "email", "password", "number"].includes(target.type)) return;
  if (target instanceof HTMLTextAreaElement || (target instanceof HTMLElement && target.isContentEditable)) return;
  event.preventDefault();
}
