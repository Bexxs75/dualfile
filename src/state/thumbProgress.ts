// Fortschritt der Miniaturen je Fenster („Miniaturen x von y“ in der Fußzeile, #43). Ein winziger
// Speicher außerhalb des App-Zustands: er ändert sich oft und gehört nicht in Speicherung und Reducer.
import { useSyncExternalStore } from "react";
import type { WinIdx } from "../app/state";

export interface ThumbProgress { done: number; total: number; /** Fernziel ohne Erlaubnis: nichts wird geladen. */ off: boolean }

const values: [ThumbProgress | null, ThumbProgress | null] = [null, null];
const listeners = new Set<() => void>();

export function setThumbProgress(w: WinIdx, value: ThumbProgress | null): void {
  const old = values[w];
  if (old === value || (old && value && old.done === value.done && old.total === value.total && old.off === value.off)) return;
  values[w] = value;
  listeners.forEach(listener => listener());
}

export function useThumbProgress(w: WinIdx): ThumbProgress | null {
  return useSyncExternalStore(listener => { listeners.add(listener); return () => { listeners.delete(listener); }; }, () => values[w], () => null);
}
