import { useLayoutEffect, useRef } from "react";

const NATIVE = typeof CSS !== "undefined" && !!CSS.supports?.("field-sizing", "content");

/** Grows a textarea with its text where WebKit cannot do it itself (`field-sizing`, before Safari 26.2). */
export function useAutosize(value: string) {
  const ref = useRef<HTMLTextAreaElement>(null);
  useLayoutEffect(() => {
    const el = ref.current;
    if (NATIVE || !el) return;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight + el.offsetHeight - el.clientHeight}px`;
  }, [value]);
  return ref;
}
