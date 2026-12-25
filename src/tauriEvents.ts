import { listen } from "@tauri-apps/api/event";

export function isTauriRuntime(): boolean {
  return (
    typeof window !== "undefined" &&
    ("__TAURI_INTERNALS__" in window || "__TAURI__" in window)
  );
}

type LocalListener = (payload: unknown) => void;
const localBus = new Map<string, Set<LocalListener>>();

export function emitAppEvent<T>(eventName: string, payload: T): void {
  const set = localBus.get(eventName);
  if (!set) return;
  for (const fn of set) {
    try {
      fn(payload);
    } catch {
      // ignore listener errors
    }
  }
}

export async function safeListen<T>(
  eventName: string,
  handler: (event: { payload: T }) => void
): Promise<() => void> {
  const localFn: LocalListener = (payload) => handler({ payload: payload as T });
  let set = localBus.get(eventName);
  if (!set) {
    set = new Set();
    localBus.set(eventName, set);
  }
  set.add(localFn);
  const removeLocal = () => {
    localBus.get(eventName)?.delete(localFn);
  };

  if (!isTauriRuntime()) {
    return removeLocal;
  }

  try {
    const unlistenTauri = await listen<T>(eventName, (ev) =>
      handler({ payload: ev.payload })
    );
    return () => {
      removeLocal();
      unlistenTauri();
    };
  } catch {
    return removeLocal;
  }
}
