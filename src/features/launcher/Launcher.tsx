import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { commands } from "../../bindings";
import { errorText, t } from "../../i18n";
import { search } from "./search";

type Kind = "server" | "repo" | "action";

interface Item {
  key: string;
  kind: Kind;
  label: string;
  run: () => Promise<unknown>;
}

// `mi-vpn-1734000000000` → `mi-vpn`.
const profileLabel = (id: string) => id.replace(/-\d+$/, "");

/** Servidores, proyectos y acciones del momento. */
async function load(): Promise<Item[]> {
  const [servers, repos, status, profiles] = await Promise.all([
    commands.serverList(),
    commands.repoList(),
    commands.vpnStatus(),
    commands.vpnProfiles(),
  ]);
  const items: Item[] = [
    ...servers.map((s): Item => ({
      key: `s${s.id}`,
      kind: "server",
      label: `${s.favorite ? "★ " : ""}${s.name}`,
      run: () => commands.terminalWindowOpen(s.id),
    })),
    ...repos.map((r): Item => ({
      key: `r${r.id}`,
      kind: "repo",
      label: r.name,
      run: () => commands.repoOpenEditor(r.id),
    })),
  ];
  const idle = status.state === "disconnected" || status.state === "error";
  if (idle) {
    // Solo perfiles con credenciales en Keychain: el launcher no pide contraseña.
    const saved = await Promise.all(profiles.map((p) => commands.vpnHasCredentials(p).catch(() => false)));
    profiles
      .filter((_, i) => saved[i])
      .forEach((p) =>
        items.push({
          key: `v${p}`,
          kind: "action",
          label: t.launcherVpnConnect(profileLabel(p)),
          run: () => commands.vpnConnect(p, null, null, null, false),
        }),
      );
  } else {
    items.push({ key: "vd", kind: "action", label: t.launcherVpnDisconnect, run: commands.vpnDisconnect });
  }
  items.push(
    { key: "open", kind: "action", label: t.trayOpenApp, run: commands.windowShowMain },
    { key: "quit", kind: "action", label: t.trayQuit, run: commands.appQuit },
  );
  return items;
}

/** Ventana del atajo global (ADR-014). */
export function Launcher() {
  const [items, setItems] = useState<Item[]>([]);
  const [query, setQuery] = useState("");
  const [sel, setSel] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const input = useRef<HTMLInputElement>(null);

  // Precalentada: se recarga y se limpia cada vez que se muestra.
  const reset = useCallback(() => {
    setQuery("");
    setSel(0);
    setError(null);
    input.current?.focus();
    load().then(setItems, (e) => setError(errorText(e)));
  }, []);

  useEffect(() => {
    reset();
    window.addEventListener("focus", reset);
    return () => window.removeEventListener("focus", reset);
  }, [reset]);

  const results = useMemo(() => search(items, query, (x) => x.label), [items, query]);

  const run = async (item: Item | undefined) => {
    if (!item) return;
    try {
      await item.run();
      await commands.launcherHide();
    } catch (e) {
      setError(t.error(errorText(e)));
    }
  };

  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") commands.launcherHide();
    else if (e.key === "ArrowDown") setSel((s) => Math.min(s + 1, results.length - 1));
    else if (e.key === "ArrowUp") setSel((s) => Math.max(s - 1, 0));
    else if (e.key === "Enter") run(results[sel]);
    else return;
    e.preventDefault();
  };

  return (
    <main className="launcher" onKeyDown={onKey}>
      <input
        ref={input}
        autoFocus
        value={query}
        placeholder={t.launcherPlaceholder}
        aria-label={t.launcherPlaceholder}
        onChange={(e) => {
          setQuery(e.target.value);
          setSel(0);
        }}
      />
      {error && <p className="error">{error}</p>}
      <ul role="listbox">
        {results.length === 0 && <li className="hint">{t.launcherEmpty}</li>}
        {results.map((x, i) => (
          <li
            key={x.key}
            role="option"
            aria-selected={i === sel}
            className={i === sel ? "selected" : ""}
            onMouseMove={() => setSel(i)}
            onClick={() => run(x)}
          >
            <span>{x.label}</span>
            <span className="hint">{t.launcherKind[x.kind]}</span>
          </li>
        ))}
      </ul>
    </main>
  );
}
