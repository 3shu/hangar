// Fuente de las claves: es.ts se tipa contra este objeto (ADR-009).
export const en = {
  appVersion: (name: string, version: string) => `${name} v${version}`,
  error: (message: string) => `Error: ${message}`,
};

export type Messages = typeof en;
