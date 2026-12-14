import type { RepoStatus_Serialize } from "../../bindings";

/** Resumen sin palabras (no depende del idioma): `main ↑1 ↓2 · ✎3 +2 ⚠1`, o `✓` si está limpio. */
export function describeStatus(s: RepoStatus_Serialize): string {
  const head = [s.branch ?? "HEAD", s.ahead && `↑${s.ahead}`, s.behind && `↓${s.behind}`];
  const tree = [s.changed && `✎${s.changed}`, s.untracked && `+${s.untracked}`, s.conflicts && `⚠${s.conflicts}`];
  const work = tree.filter(Boolean).join(" ") || "✓";
  return `${head.filter(Boolean).join(" ")} · ${work}`;
}
