import { useEffect, useRef, useState } from "react";
import { plainStudyText } from "./studyCopy";

type Feedback = "copiedMarkdown" | "copiedPlain" | "copiedTranscript" | "copyEmpty" | "copyMissingTranslation" | "copyFailed";
type Format = "markdown" | "plain" | "transcript";
const doubleClickMs = 450;

async function writeText(text: string) {
  if (navigator.clipboard?.writeText) return navigator.clipboard.writeText(text);
  // A NAS opened directly over HTTP may lack the async API. Supply only our
  // payload to the copy event, without moving the user's focus or selection.
  let supplied = false;
  function onCopy(event: ClipboardEvent) {
    event.preventDefault();
    if (!event.clipboardData) return;
    event.clipboardData.setData("text/plain", text);
    supplied = true;
  }
  document.addEventListener("copy", onCopy, true);
  try {
    if (!document.execCommand("copy") || !supplied) throw new Error("Copy unavailable");
  } finally {
    document.removeEventListener("copy", onCopy, true);
  }
}

export function useMaterialCopy(scope: string) {
  const [feedback, setFeedback] = useState<Feedback | null>(null);
  const pending = useRef<((format: Format | null) => void) | null>(null);
  const latest = useRef(0);

  function cancel() {
    latest.current++;
    pending.current?.(null);
  }

  useEffect(() => {
    setFeedback(null);
    return cancel;
  }, [scope]);

  useEffect(() => {
    if (!feedback) return;
    const timer = window.setTimeout(() => setFeedback(null), 2000);
    return () => window.clearTimeout(timer);
  }, [feedback]);

  async function copyMaterial(text: string | null, format: Format, waitForDoubleClick = false) {
    if (format === "plain" && pending.current) {
      pending.current("plain");
      return;
    }
    cancel();
    const operation = latest.current;
    if (!text?.trim()) {
      setFeedback(text === null ? "copyMissingTranslation" : "copyEmpty");
      return;
    }
    setFeedback(null);
    try {
      if (waitForDoubleClick) {
        // Start the write during the user gesture (required by WebKit), but
        // choose the payload only once, after the second click or the timeout.
        const choice = new Promise<Format | null>((resolve) => {
          const timer = window.setTimeout(() => finish("markdown"), doubleClickMs);
          function finish(value: Format | null) {
            window.clearTimeout(timer);
            pending.current = null;
            resolve(value);
          }
          pending.current = finish;
        });
        const content = choice.then((value) => {
          if (!value) return null;
          format = value;
          return value === "plain" ? plainStudyText(text) : text;
        });
        if (navigator.clipboard?.write && typeof ClipboardItem !== "undefined") {
          const data = content.then((value) => {
            if (value === null) throw new DOMException("Cancelled", "AbortError");
            return new Blob([value], { type: "text/plain" });
          });
          // Some browsers can deny the write before consuming the promise.
          void data.catch(() => {});
          await navigator.clipboard.write([new ClipboardItem({ "text/plain": data })]);
        } else {
          const value = await content;
          if (value === null || operation !== latest.current) return;
          await writeText(value);
        }
      } else {
        await writeText(format === "plain" ? plainStudyText(text) : text);
      }
      if (operation === latest.current) {
        setFeedback(format === "transcript" ? "copiedTranscript" : format === "plain" ? "copiedPlain" : "copiedMarkdown");
      }
    } catch {
      if (operation === latest.current) {
        cancel();
        setFeedback("copyFailed");
      }
    }
  }

  return { feedback, copyMaterial };
}
