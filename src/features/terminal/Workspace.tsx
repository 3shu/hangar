import { useCallback, useEffect, useRef, useState, type Dispatch, type ReactNode, type SetStateAction } from "react";
import "@xterm/xterm/css/xterm.css";
import { commands, events } from "../../bindings";
import { EnvBadge } from "../servers/EnvBadge";
import { errorText, t } from "../../i18n";
import { OPEN_REPO, OPEN_LOCAL,
  OPEN_SSH, type OpenRepoDetail, type OpenSshDetail } from "./openSsh";
import { IconButton, Status } from "../shell/icons";
import { activateTab, closeTab, orphanNav, orphanTabs, type Nav, type TabRef } from "../shell/nav";
import { TermSession } from "./session";
import { parseTabs, type SavedTab } from "./tabs";

/** `id` es el de la sesión en Rust; las locales no tienen servidor ni ambiente (spec 6.5). */
interface Tab extends SavedTab {
  session: TermSession;
  n: number;
  exited: boolean;
}

// Las pestañas vivas: sobreviven a una recarga del webview, no al cierre de la app.
const STORAGE_KEY = "hangar.terminals";
// StrictMode monta dos veces en desarrollo: restaurar una sola vez.
let restoring: Promise<[TermSession, SavedTab][]> | null = null;

function restore(host: HTMLElement): Promise<[TermSession, SavedTab][]> {
  restoring ??= (async () => {
    const alive = await Promise.all(
      parseTabs(sessionStorage.getItem(STORAGE_KEY)).map((tab) =>
        TermSession.attach(host, tab.id).then(
          (s): [TermSession, SavedTab] => [s, tab],
          () => null,
        ),
      ),
    );
    return alive.filter((x) => x !== null);
  })();
  return restoring;
}

/** Lo que `App` sabe de cada pestaña. */
export interface OpenTab extends TabRef {
  label: string;
}

interface Props {
  nav: Nav;
  setNav: Dispatch<SetStateAction<Nav>>;
  onTabs: (tabs: OpenTab[]) => void;
  /** `App` la tiene oculta, no desmontada (ADR-020): no hay que medir ni enfocar. */
  hidden: boolean;
  /** Abrir una terminal local al montar si no hay ninguna que restaurar. */
  autoOpen: boolean;
  /** Servidores que existen; `null` si no se pudieron leer. */
  serverIds: Set<number> | null;
  /** Se muestra en lugar de la terminal cuando no hay pestaña activa. */
  children: ReactNode;
}

export function TerminalWorkspace({ nav, setNav, onTabs, hidden, autoOpen, serverIds, children }: Props) {
  // Solo cuenta al montar: añadir el primer servidor no debe abrir una terminal sola.
  const [openAtStart] = useState(autoOpen);
  const hostRef = useRef<HTMLDivElement>(null);
  const [tabs, setTabs] = useState<Tab[]>([]);
  const [error, setError] = useState<string | null>(null);
  const counter = useRef(0);

  const add = useCallback(
    (session: TermSession, info: Omit<SavedTab, "id">) => {
      const tab = { ...info, id: session.id, session, n: ++counter.current, exited: false };
      setTabs((ts) => [...ts, tab]);
      setNav((n) => activateTab(n, tab));
    },
    [setNav],
  );

  const openWith = useCallback(
    async (opener: (host: HTMLElement) => Promise<TermSession>, info: Omit<SavedTab, "id">) => {
      if (!hostRef.current) return;
      try {
        add(await opener(hostRef.current), info);
        setError(null);
      } catch (e) {
        setError(errorText(e));
        setNav((n) => ({ ...n, section: null })); // el error se ve en esta área
      }
    },
    [add, setNav],
  );

  const openNew = useCallback(() => openWith(TermSession.open, { serverId: null }), [openWith]);

  useEffect(() => {
    const onSsh = (e: Event) => {
      const { id, name, env } = (e as CustomEvent<OpenSshDetail>).detail;
      openWith((host) => TermSession.openSsh(host, id), { serverId: id, label: name, env });
    };
    const onRepo = (e: Event) => {
      const { id, name } = (e as CustomEvent<OpenRepoDetail>).detail;
      openWith((host) => TermSession.openRepo(host, id), { serverId: null, label: name });
    };
    window.addEventListener(OPEN_LOCAL, openNew);
    window.addEventListener(OPEN_SSH, onSsh);
    window.addEventListener(OPEN_REPO, onRepo);
    return () => {
      window.removeEventListener(OPEN_LOCAL, openNew);
      window.removeEventListener(OPEN_SSH, onSsh);
      window.removeEventListener(OPEN_REPO, onRepo);
    };
  }, [openWith, openNew]);

  const close = (tab: Tab) => {
    // ponytail: sin confirmación si hay un proceso en primer plano (spec 6.3); necesita
    // un comando que consulte el grupo en primer plano del PTY (tcgetpgrp).
    commands.terminalClose(tab.id).catch((e) => console.warn("terminal:", e));
    tab.session.dispose();
    setNav((n) => closeTab(n, tab.id, tabs));
    setTabs((ts) => ts.filter((x) => x !== tab));
  };

  useEffect(() => {
    const host = hostRef.current;
    // Recarga en caliente: las pestañas siguen montadas y `restore` crearía vistas
    // huérfanas (fuera de `tabs`, nunca ocultas) que tapan a las nuevas.
    if (!host || counter.current > 0) return;
    let live = true;
    restore(host).then((sessions) => {
      if (!live || counter.current > 0) return;
      sessions.forEach(([session, tab]) => add(session, tab));
      if (sessions.length === 0 && openAtStart) openNew();
    });
    return () => {
      live = false;
    };
  }, [add, openNew, openAtStart]);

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
    const saved = tabs.map(({ id, serverId, label, env }): SavedTab => ({ id, serverId, label, env }));
    sessionStorage.setItem(STORAGE_KEY, JSON.stringify(saved));
    onTabs(tabs.map(({ id, serverId, label, n }) => ({ id, serverId, label: label ?? t.terminalTab(n) })));
  }, [tabs, onTabs]);

  useEffect(() => {
    if (!serverIds) return;
    setTabs((ts) => orphanTabs(ts, serverIds));
    setNav((n) => orphanNav(n, serverIds));
  }, [tabs, serverIds, setNav]);

  // Las pestañas inactivas se ocultan, no se desmontan (ADR-003).
  useEffect(() => {
    for (const { session, id } of tabs) {
      const on = id === nav.tabId;
      session.element.style.display = on ? "" : "none";
      if (on && !hidden) {
        session.refit();
        session.focus();
      }
    }
  }, [tabs, nav.tabId, hidden]);

  const activeEnv = tabs.find((x) => x.id === nav.tabId)?.env;

  return (
    <section className="workspace">
      <div className="tabs" role="tablist" aria-label={t.terminals}>
        {tabs.map((tab) => (
          <div key={tab.id} className={tab.id === nav.tabId ? "tab active" : "tab"}>
            <button type="button" role="tab" aria-selected={tab.id === nav.tabId} onClick={() => setNav((n) => activateTab(n, tab))}>
              <span className={tab.exited ? "tab-label exited" : "tab-label"}>{tab.label ?? t.terminalTab(tab.n)}</span>
              {tab.env && <EnvBadge env={tab.env} />}
            </button>
            <button type="button" className="tab-close" aria-label={t.closeTerminal} title={t.closeTerminal} onClick={() => close(tab)}>
              ×
            </button>
          </div>
        ))}
        <button className="tab-new" aria-label={t.newTerminal} title={t.newTerminal} onClick={openNew}>
          +
        </button>
      </div>
      {error && (
        <div role="alert" className="banner error-text">
          <Status tone="error" />
          <p>{t.error(error)}</p>
          <IconButton name="close" label={t.dismiss} onClick={() => setError(null)} />
        </div>
      )}
      {activeEnv && <div className={`env-strip ${activeEnv}`}>{t.serverEnv[activeEnv]}</div>}
      {/* La terminal conserva su sitio debajo: así una sesión nueva mide bien al abrirse. */}
      <div className="term-stack">
        <div className="term-area" ref={hostRef} />
        {nav.tabId === null && children}
      </div>
    </section>
  );
}
