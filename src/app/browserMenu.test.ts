import { expect, test } from "vitest";
import { suppressBrowserMenu } from "./browserMenu";

test.each([
  ["div", "", true], ["button", "", true], ["input", "checkbox", true],
  ["input", "text", false], ["input", "password", false], ["input", "number", false], ["textarea", "", false],
] as const)("context menu on %s %s", (tag, type, blocked) => {
  const backdrop = document.createElement("div");
  const target = backdrop.appendChild(document.createElement(tag));
  if (type) target.setAttribute("type", type);
  backdrop.addEventListener("contextmenu", suppressBrowserMenu);
  const event = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
  target.dispatchEvent(event);
  expect(event.defaultPrevented).toBe(blocked);
});
