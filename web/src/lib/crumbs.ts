// 面包屑超过 4 级时中间折叠。

import type { PageRef } from "../api/client";

export const MAX_VISIBLE_CRUMBS = 4;

export type CrumbItem =
  | { kind: "crumb"; crumb: PageRef }
  | { kind: "more"; hidden: PageRef[] };

export function foldCrumbs(crumbs: PageRef[]): CrumbItem[] {
  if (crumbs.length <= MAX_VISIBLE_CRUMBS) {
    return crumbs.map((crumb) => ({ kind: "crumb" as const, crumb }));
  }
  const first = crumbs[0];
  const prev = crumbs[crumbs.length - 2];
  const last = crumbs[crumbs.length - 1];
  if (!first || !prev || !last) {
    return crumbs.map((crumb) => ({ kind: "crumb" as const, crumb }));
  }
  return [
    { kind: "crumb", crumb: first },
    { kind: "more", hidden: crumbs.slice(1, crumbs.length - 2) },
    { kind: "crumb", crumb: prev },
    { kind: "crumb", crumb: last },
  ];
}
