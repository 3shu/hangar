import { useCallback, useEffect, useRef, useState } from "react";
import "@xterm/xterm/css/xterm.css";
import { commands, events, type Environment } from "../../bindings";
import { EnvBadge } from "../servers/ServerPanel";
import { t } from "../../i18n";
import { OPEN_REPO, OPEN_SSH, type OpenRepoDetail, type OpenSshDetail } from "./openSsh";
import { TermSession } from "./session";

interface Tab {
  session: TermSession;
  n: number;
  exited: boolean;
  /** Nombre del servidor en las pestañas ssh; tras recargar el webview vuelve a número. */
  label?: string;
  /** Ambiente del servidor (spec 6.5); las pestañas locales no tienen. */
  env?: Environment;
}

// Ids de las sesiones vivas: sobreviven a una recarga del webview, no al cierre de la app.
const STORAGE_KEY = "hangar.terminals";
// StrictMode monta dos veces en desarrollo: restaurar una sola vez.
let restoring: Promise<TermSession[]> | null = null;

function restore(host: HTMLElement): Promise<TermSession[]> {
  restoring ??= (async () => {
    const ids: number[] = JSON.parse(sessionStorage.getItem(STORAGE_KEY) ?? "[]");
    const alive = await Promise.all(
      ids.map((id) => TermSession.attach(host, id).catch(() => null)),
    );
    return alive.filter((s): s is TermSession => s !== null);
  })();
  return restoring;
}

export function TerminalWorkspace() {
  const hostRef = useRef<HTMLDivElement>(null);
  const [tabs, setTabs] = useState<Tab[]>([]);
  const [active, setActive] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const counter = useRef(0);

  const add = useCallback((session: TermSession, label?: string, env?: Environment) => {
    const tab = { session, n: ++counter.current, exited: false, label, env };
    setTabs((ts) => [...ts, tab]);
    setActive(session.id);
  }, []);

  const openWith = useCallback(
    async (opener: (host: HTMLElement) => Promise<TermSession>, label?: string, env?: Environment) => {
      if (!hostRef.current) return;
      try {
        add(await opener(hostRef.current), label, env);
        setError(null);
      } catch (e) {
        setError(String(e instanceof Object && "message" in e ? e.message : e));
      }
    },
    [add],
  );

  const openNew = useCallback(() => openWith(TermSession.open), [openWith]);

  useEffect(() => {
    const onSsh = (e: Event) => {
      const { id, name, env } = (e as CustomEvent<OpenSshDetail>).detail;
      openWith((host) => TermSession.openSsh(host, id), name, env);
    };
    const onRepo = (e: Event) => {
      const { id, name } = (e as CustomEvent<OpenRepoDetail>).detail;
      openWith((host) => TermSession.openRepo(host, id), name);
    };
    window.addEventListener(OPEN_SSH, onSsh);
    window.addEventListener(OPEN_REPO, onRepo);
    return () => {
      window.removeEventListener(OPEN_SSH, onSsh);
      window.removeEventListener(OPEN_REPO, onRepo);
    };
  }, [openWith]);

  const close = useCallback((tab: Tab) => {
    // ponytail: sin confirmación si hay un proceso en primer plano (spec 6.3); necesita
    // un comando que consulte el grupo en primer plano del PTY (tcgetpgrp).
    commands.terminalClose(tab.session.id).catch((e) => console.warn("terminal:", e));
    tab.session.dispose();
    setTabs((ts) => {
      const rest = ts.filter((x) => x !== tab);
      setActive((a) => (a === tab.session.id ? (rest[rest.length - 1]?.session.id ?? null) : a));
      return rest;
    });
  }, []);

  useEffect(() => {
    const host = hostRef.current;
    // Recarga en caliente: las pestañas siguen montadas y `restore` crearía vistas
    // huérfanas (fuera de `tabs`, nunca ocultas) que tapan a las nuevas.
    if (!host || counter.current > 0) return;
    let live = true;
    restore(host).then((sessions) => {
      if (!live || counter.current > 0) return;
      sessions.forEach((x) => add(x));
      if (sessions.length === 0) openNew();
    });
    return () => {
      live = false;
    };
  }, [add, openNew]);

  useEffect(() => {
    const off = events.terminalExited.listen(({ payload }) => {
      setTabs((ts) =>
        ts.map((x) => {
          if (x.session.id !== payload.id) return x;
          // Idempotente: StrictMode puede llamar dos veces al actualizador.
          if (!x.session.exited) {
            x.session.markExited();
            x.session.term.write(`\r\n${t.terminalExited}\r\n`);
          }
          return { ...x, exited: true };
        }),
      );
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  useEffect(() => {
    sessionStorage.setItem(STORAGE_KEY, JSON.stringify(tabs.map((x) => x.session.id)));
  }, [tabs]);

  // Las pestañas inactivas se ocultan, no se desmontan (ADR-003).
  useEffect(() => {
    for (const { session } of tabs) {
      const on = session.id === active;
      session.element.style.display = on ? "" : "none";
      if (on) {
        session.refit();
        session.focus();
      }
    }
  }, [tabs, active]);

  const activeEnv = tabs.find((x) => x.session.id === active)?.env;

  return (
    <section className="workspace">
      <nav className="tabs" role="tablist">
        {tabs.map((tab) => (
          <div
            key={tab.session.id}
            role="tab"
            aria-selected={tab.session.id === active}
            className={tab.session.id === active ? "tab active" : "tab"}
            onClick={() => setActive(tab.session.id)}
          >
            <span className={tab.exited ? "tab-label exited" : "tab-label"}>
              {tab.label ?? t.terminalTab(tab.n)}
            </span>
            {tab.env && <EnvBadge env={tab.env} />}
            <button
              className="tab-close"
              aria-label={t.closeTerminal}
              onClick={(e) => {
                e.stopPropagation();
                close(tab);
              }}
            >
              ×
            </button>
          </div>
        ))}
        <button className="tab-new" aria-label={t.newTerminal} title={t.newTerminal} onClick={openNew}>
          +
        </button>
      </nav>
      {error && (
        <p role="alert" className="error">
          {t.error(error)}
        </p>
      )}
      <div className={`term-area ${activeEnv ?? ""}`} ref={hostRef} />
    </section>
  );
}
