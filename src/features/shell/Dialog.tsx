import { useId, useLayoutEffect, useRef, type ReactNode } from "react";

/** `<dialog>` modal nativo: atrapa el foco, cierra con Escape y devuelve el foco al cerrar. */
export function Dialog({ title, onClose, children }: { title: string; onClose: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();

  // `useLayoutEffect`: al desmontar, `close()` debe correr con el elemento aún en el DOM
  // para que el navegador devuelva el foco.
  useLayoutEffect(() => {
    const d = ref.current;
    d?.showModal();
    return () => d?.close();
  }, []);

  return (
    <dialog
      ref={ref}
      className="dialog"
      aria-labelledby={id}
      onCancel={(e) => {
        e.preventDefault(); // lo cierra React al desmontarlo
        onClose();
      }}
    >
      <h2 id={id}>{title}</h2>
      {children}
    </dialog>
  );
}
