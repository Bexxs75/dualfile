import { compileGlob } from "../settings/exclusions";
import { extension, groupsByExtension } from "../state/fileGroup";
import type { SortReason, SortRow, SortRule, SortSettings, SortWhen } from "./types";

export const sortKinds = ["image", "video", "audio", "document", "archive", "code", "font", "model3d", "data", "program"] as const;
export const emptySortWhen = (): SortWhen => ({
  extensions: [], namePattern: null, ignoreCase: false, kinds: [],
  sizeMin: null, sizeMax: null, dateFrom: null, dateTo: null,
});
const bytes = (value: string) => new TextEncoder().encode(value).length;

export function sampleTarget(template: string): string {
  return template.replaceAll("{YYYY}", "2024").replaceAll("{MM}", "03").replaceAll("{DD}", "05").replaceAll("{ext}", "jpg");
}

function dateValid(value: string): boolean {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(value)) return false;
  const [year, month, day] = value.split("-").map(Number);
  const date = new Date(Date.UTC(year!, month! - 1, day!));
  return date.getUTCFullYear() === year && date.getUTCMonth() + 1 === month && date.getUTCDate() === day;
}

function safeTarget(target: string): boolean {
  const segments = target.split("/");
  return segments.length <= 4 && segments.every(part => !/^[\p{White_Space}]*$/u.test(part) && part !== "." && part !== ".." && !/[\\\0]/.test(part) && bytes(part) <= 255);
}

export type SortField = "name" | "conditions" | "extensions" | "namePattern" | "kinds" | "size" | "dates" | "target";

export function invalidSortFields(rule: SortRule): SortField[] {
  const { when } = rule;
  const validSize = (value: number | null) => value === null || (Number.isInteger(value) && value >= 0 && value <= 2 ** 53);
  const validDate = (value: string | null) => value === null || (dateValid(value) && value >= "1970-01-01" && value <= "2100-12-31");
  const errors: SortField[] = [];
  if (!rule.name || [...rule.name].length > 60 || rule.name.includes("\0")) errors.push("name");
  if (!(when.extensions.length || when.namePattern !== null || when.kinds.length || when.sizeMin !== null || when.sizeMax !== null || when.dateFrom || when.dateTo)) errors.push("conditions");
  if (when.extensions.length > 20 || when.extensions.some(value => !value || [...value].length > 16 || /[\p{White_Space},./\\\0]/u.test(value))) errors.push("extensions");
  if (when.namePattern !== null && (when.namePattern === "." || when.namePattern === ".." || !(compileGlob(when.namePattern, when.ignoreCase, true) instanceof RegExp))) errors.push("namePattern");
  if (when.kinds.length > 10 || when.kinds.some(kind => !sortKinds.some(known => kind === known))) errors.push("kinds");
  if (!validSize(when.sizeMin) || !validSize(when.sizeMax) || (when.sizeMin !== null && when.sizeMax !== null && when.sizeMin > when.sizeMax)) errors.push("size");
  if (!validDate(when.dateFrom) || !validDate(when.dateTo) || (when.dateFrom && when.dateTo && when.dateFrom > when.dateTo)) errors.push("dates");
  if (bytes(rule.target) > 200 || !safeTarget(sampleTarget(rule.target))) errors.push("target");
  return errors;
}

export function validSortSettings(settings: SortSettings): boolean {
  return settings.rules.length <= 30 && new Set(settings.rules.map(rule => rule.id)).size === settings.rules.length &&
    settings.rules.every(rule => rule.id.length > 0 && bytes(rule.id) <= 128 && !invalidSortFields(rule).length) &&
    bytes(JSON.stringify({ rules: settings.rules.map(rule => ({
      ...rule, when: {
        extensions: rule.when.extensions, name_pattern: rule.when.namePattern, ignore_case: rule.when.ignoreCase,
        kinds: rule.when.kinds, size_min: rule.when.sizeMin, size_max: rule.when.sizeMax,
        date_from: rule.when.dateFrom, date_to: rule.when.dateTo,
      },
    })) })) <= 64 * 1024 &&
    !/[\uD800-\uDFFF]/u.test(settings.rules.flatMap(rule => [
      rule.id, rule.name, rule.target, rule.when.namePattern ?? "", ...rule.when.extensions,
    ]).join("\0"));
}

export function sortMatcher(rules: readonly SortRule[], now = new Date()) {
  const compiled = rules.filter(rule => rule.enabled && !invalidSortFields(rule).length)
    .map(rule => ({ rule, glob: rule.when.namePattern === null ? null : compileGlob(rule.when.namePattern, rule.when.ignoreCase, true) }));
  return (file: { name: string; size: number; modified: number | null; exif?: string | null; readable?: boolean }): SortRow => {
    const { name, size, modified } = file;
    const ext = extension(name);
    const row: SortRow = { name, size, modified, outcome: "unassigned", ruleId: null, ruleName: null, targetDir: null, targetDirExists: null, reason: "noRule", dateText: null };
    const time = modified === null || modified < 0 ? null : new Date(modified);
    const localDate = time && Number.isFinite(time.getTime()) && time.getFullYear() > 0 && time.getFullYear() <= 9999
      ? [String(time.getFullYear()).padStart(4, "0"), String(time.getMonth() + 1).padStart(2, "0"), String(time.getDate()).padStart(2, "0")].join("-") : null;
    const unassigned = (reason: SortReason): SortRow => ({ ...row, reason });
    for (const { rule, glob } of compiled) {
      const { when } = rule;
      if ((when.extensions.length && (!ext || !when.extensions.some(value => value.toLowerCase() === ext)))
        || (glob !== null && (!(glob instanceof RegExp) || !glob.test(name)))
        || (when.sizeMin !== null && size < when.sizeMin) || (when.sizeMax !== null && size > when.sizeMax)) continue;
      if (when.kinds.length) {
        const kind = groupsByExtension.get(ext);
        if (!kind || !when.kinds.includes(kind)) continue;
      }
      if (when.dateFrom || when.dateTo) {
        if (!localDate) return { ...unassigned("modifiedMissing"), ruleId: rule.id, ruleName: rule.name };
        if ((when.dateFrom && localDate < when.dateFrom) || (when.dateTo && localDate > when.dateTo)) continue;
      }
      if (when.kinds.length && ext === "ts") { row.reason = "typeAmbiguous"; continue; }
      row.ruleId = rule.id;
      row.ruleName = rule.name;
      let target = rule.target;
      if (/\{(?:YYYY|MM|DD)\}/.test(target)) {
        let date = localDate;
        if (rule.date === "exif") {
          if (file.readable === false || size > 64 * 1024 * 1024) return unassigned("dateUnreadable");
          if (file.exif == null) return unassigned("dateMissing");
          const match = /^(\d{4}):(\d\d):(\d\d) (\d\d):(\d\d):(\d\d)$/.exec(file.exif);
          if (!match || +match[4]! > 23 || +match[5]! > 59 || +match[6]! > 60) return unassigned("dateInvalid");
          date = match.slice(1, 4).join("-");
          const year = +match[1]!;
          // Validate calendar fields before plausibility, including years below 100.
          const probe = new Date(0);
          probe.setUTCFullYear(year, +match[2]! - 1, +match[3]!);
          if (!year || probe.getUTCFullYear() !== year || probe.getUTCMonth() + 1 !== +match[2]! || probe.getUTCDate() !== +match[3]!) return unassigned("dateInvalid");
          if (year < 1990 || year > now.getFullYear() + 1) return unassigned("dateImplausible");
        }
        if (!date) return unassigned("modifiedMissing");
        row.dateText = date;
        target = target.replaceAll("{YYYY}", date.slice(0, 4)).replaceAll("{MM}", date.slice(5, 7)).replaceAll("{DD}", date.slice(8));
      }
      if (target.includes("{ext}") && !ext) return unassigned("extMissing");
      target = target.replaceAll("{ext}", ext);
      if (!safeTarget(target)) return unassigned("templateInvalid");
      return { ...row, outcome: "move", reason: null, targetDir: target };
    }
    return row;
  };
}
