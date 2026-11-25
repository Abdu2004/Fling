import { useAppStore } from "../store/appStore";
import { cx } from "./ui";
import { AlertIcon, CheckIcon, XIcon } from "./Icons";

export function Toasts() {
  const toasts = useAppStore((state) => state.toasts);
  const dismiss = useAppStore((state) => state.dismissToast);

  return (
    <div
      className="pointer-events-none fixed inset-x-0 bottom-24 z-[60] flex flex-col items-center gap-2 px-4 sm:bottom-8"
      aria-live="polite"
      aria-atomic="false"
    >
      {toasts.map((toast) => (
        <div
          key={toast.id}
          role="status"
          className={cx(
            "rise pointer-events-auto flex w-full max-w-sm items-center gap-2.5 rounded-2xl border px-3.5 py-3 text-sm shadow-xl backdrop-blur",
            toast.tone === "success" && "border-success/30 bg-surface text-success",
            toast.tone === "danger" && "border-danger/30 bg-surface text-danger",
            toast.tone === "info" && "border-line bg-surface text-text",
          )}
        >
          <span className="shrink-0">
            {toast.tone === "success" ? (
              <CheckIcon size={17} />
            ) : toast.tone === "danger" ? (
              <AlertIcon size={17} />
            ) : (
              <span className="block size-1.5 rounded-full bg-primary" />
            )}
          </span>
          <p className="min-w-0 flex-1 leading-snug">{toast.message}</p>
          <button
            type="button"
            aria-label="Dismiss"
            className="shrink-0 rounded-lg p-1 opacity-60 hover:opacity-100"
            onClick={() => dismiss(toast.id)}
          >
            <XIcon size={14} />
          </button>
        </div>
      ))}
    </div>
  );
}
