import { useEffect, useRef, useState } from "react";
import { FileThumb } from "../files/FileVisual";
import { kindForName } from "../files/browser";
import { useAppStore } from "../store/appStore";

/** Desktop-only drag target. Paths come from the OS; file bytes stay native. */
export function DropZone() {
  const [hovering, setHovering] = useState(false);
  const dragDepth = useRef(0);
  const replaceSelection = useAppStore((state) => state.replaceSelection);
  const toast = useAppStore((state) => state.toast);

  useEffect(() => {
    const onDragEnter = (event: DragEvent) => {
      if (!event.dataTransfer?.types.includes("Files")) return;
      event.preventDefault();
      dragDepth.current += 1;
      setHovering(true);
    };
    const onDragOver = (event: DragEvent) => {
      if (!event.dataTransfer?.types.includes("Files")) return;
      event.preventDefault();
      event.dataTransfer.dropEffect = "copy";
    };
    const onDragLeave = () => {
      dragDepth.current = Math.max(0, dragDepth.current - 1);
      if (dragDepth.current === 0) setHovering(false);
    };
    const onDrop = (event: DragEvent) => {
      const files = [...(event.dataTransfer?.files ?? [])];
      if (files.length === 0) return;
      event.preventDefault();
      dragDepth.current = 0;
      setHovering(false);
      replaceSelection(
        files.map((file) => ({
          id: file.name,
          name: file.name,
          path:
            (file as File & { path?: string }).path || file.name,
          kind: kindForName(file.name),
          size: file.size,
          modified: file.lastModified,
        })),
      );
      toast(`${files.length} item${files.length === 1 ? "" : "s"} ready to send`, "success");
    };
    window.addEventListener("dragenter", onDragEnter);
    window.addEventListener("dragover", onDragOver);
    window.addEventListener("dragleave", onDragLeave);
    window.addEventListener("drop", onDrop);
    return () => {
      window.removeEventListener("dragenter", onDragEnter);
      window.removeEventListener("dragover", onDragOver);
      window.removeEventListener("dragleave", onDragLeave);
      window.removeEventListener("drop", onDrop);
    };
  }, [replaceSelection, toast]);

  if (!hovering) return null;
  return (
    <div className="pointer-events-none fixed inset-0 z-[60] hidden place-items-center bg-bg/80 p-10 backdrop-blur-sm desk:grid">
      <div className="flex w-full max-w-xl flex-col items-center gap-4 rounded-3xl border-2 border-dashed border-primary bg-surface/90 px-10 py-14 text-center shadow-2xl">
        <span className="grid size-16 place-items-center rounded-2xl bg-primary/15 text-primary">
          <FileThumb
            entry={{
              kind: "folder",
              path: "drop",
              name: "Drop",
            }}
            size={56}
          />
        </span>
        <div>
          <p className="text-lg font-semibold">Drop to add to Fling</p>
          <p className="mt-1 text-sm text-muted">
            Files and folders stay on this device until you pick a recipient.
          </p>
        </div>
      </div>
    </div>
  );
}
