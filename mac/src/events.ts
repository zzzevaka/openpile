import { useEffect, useRef } from "react";
import { listen } from "@tauri-apps/api/event";

/**
 * Calls `handler` on a backend event. Subscribes once and always runs the
 * handler of the latest render, so no event is lost to a re-subscription.
 */
export function useEvent<T = unknown>(name: string, handler: (payload: T) => void) {
  const latest = useRef(handler);
  latest.current = handler;
  useEffect(() => {
    const sub = listen<T>(name, (e) => latest.current(e.payload));
    return () => {
      sub.then((unlisten) => unlisten());
    };
  }, [name]);
}
