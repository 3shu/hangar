// ADR-017: cada `commands.x` que usa una ventana debe estar concedido en su capability.
// Recorre los imports relativos desde la vista de cada ventana (como `main.tsx`).
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, normalize } from "node:path";
import { test } from "node:test";

const VIEWS: Record<string, string> = {
  main: "src/App.tsx",
  compact: "src/features/tray/Compact.tsx",
  launcher: "src/features/launcher/Launcher.tsx",
  terminal: "src/features/terminal/TermWindow.tsx",
};
// Compact solo importa `EnvBadge` (sin comandos) de ServerPanel; seguir ese import
// le atribuiría todo el panel de servidores.
const CUT: Record<string, string[]> = { compact: ["src/features/servers/ServerPanel.tsx"] };

function resolve(from: string, spec: string): string | null {
  if (!spec.startsWith(".")) return null;
  const base = normalize(join(dirname(from), spec));
  for (const ext of [".tsx", ".ts", "/index.ts"]) if (existsSync(base + ext)) return base + ext;
  return null;
}

function usedCommands(root: string, cut: string[]): Set<string> {
  const seen = new Set<string>();
  const used = new Set<string>();
  const stack = [root, "src/i18n/index.ts"];
  while (stack.length) {
    const f = stack.pop()!;
    if (seen.has(f) || cut.includes(f) || f.startsWith("src/bindings")) continue;
    seen.add(f);
    const src = readFileSync(f, "utf8");
    for (const m of src.matchAll(/commands\s*\.\s*(\w+)/g)) used.add(m[1]);
    for (const m of src.matchAll(/from "([^"]+)"/g)) {
      const r = resolve(f, m[1]);
      if (r) stack.push(r);
    }
  }
  return used;
}

/** `vpnStatus` → `allow-vpn-status`, como los genera `tauri-build`. */
const permission = (cmd: string) => "allow-" + cmd.replace(/[A-Z]/g, (c) => "-" + c.toLowerCase());

for (const [win, root] of Object.entries(VIEWS)) {
  test(`capability ${win}: concede cada comando que usa la ventana`, () => {
    const cap = JSON.parse(readFileSync(`src-tauri/capabilities/${win}.json`, "utf8"));
    const granted = new Set<string>(cap.permissions);
    const used = usedCommands(root, CUT[win] ?? []);
    assert.ok(used.size > 0);
    const missing = [...used].map(permission).filter((p) => !granted.has(p));
    assert.deepEqual(missing, []);
    assert.ok(!granted.has("core:default"));
  });
}
