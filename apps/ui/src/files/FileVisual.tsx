import { useState } from "react";
import { useAppStore } from "../store/appStore";
import type { FileKind } from "./types";
import { extensionLabel } from "./browser";

const TONES: Record<FileKind, { text: string; bg: string; border: string }> = {
  folder: { text: "#00d8f0", bg: "rgb(0 216 240 / .12)", border: "rgb(0 216 240 / .3)" },
  image: { text: "#00d8f0", bg: "rgb(0 216 240 / .12)", border: "rgb(0 216 240 / .3)" },
  video: { text: "#8b7bff", bg: "rgb(139 123 255 / .14)", border: "rgb(139 123 255 / .35)" },
  audio: { text: "#31d0a0", bg: "rgb(49 208 160 / .12)", border: "rgb(49 208 160 / .3)" },
  pdf: { text: "#f0554d", bg: "rgb(240 85 77 / .12)", border: "rgb(240 85 77 / .32)" },
  doc: { text: "#4b9cff", bg: "rgb(75 156 255 / .13)", border: "rgb(75 156 255 / .32)" },
  sheet: { text: "#31d0a0", bg: "rgb(49 208 160 / .12)", border: "rgb(49 208 160 / .3)" },
  slide: { text: "#f0b429", bg: "rgb(240 180 41 / .12)", border: "rgb(240 180 41 / .32)" },
  text: { text: "#9fb4c7", bg: "rgb(159 180 199 / .1)", border: "rgb(159 180 199 / .26)" },
  archive: { text: "#f0b429", bg: "rgb(240 180 41 / .12)", border: "rgb(240 180 41 / .32)" },
  apk: { text: "#31d0a0", bg: "rgb(49 208 160 / .12)", border: "rgb(49 208 160 / .3)" },
  code: { text: "#4b9cff", bg: "rgb(75 156 255 / .12)", border: "rgb(75 156 255 / .3)" },
  other: { text: "#8ca3b8", bg: "rgb(140 163 184 / .1)", border: "rgb(140 163 184 / .25)" },
};

function Glyph({ kind, size }: { kind: FileKind; size: number }) {
  const common = {
    width: size,
    height: size,
    viewBox: "0 0 24 24",
    fill: "none",
    stroke: "currentColor",
    strokeWidth: 1.8,
    strokeLinecap: "round" as const,
    strokeLinejoin: "round" as const,
  };
  if (kind === "folder") {
    return (
      <svg {...common}>
        <path d="M3 7.5A2.5 2.5 0 0 1 5.5 5H9l2 2h7.5A2.5 2.5 0 0 1 21 9.5v8A2.5 2.5 0 0 1 18.5 20h-13A2.5 2.5 0 0 1 3 17.5z" />
      </svg>
    );
  }
  if (kind === "image") {
    return (
      <svg {...common}>
        <rect x="3" y="4" width="18" height="16" rx="2.5" />
        <circle cx="9" cy="10" r="1.6" />
        <path d="m4 18 5.5-5 4 3.5L17 13l4 4" />
      </svg>
    );
  }
  if (kind === "video") {
    return (
      <svg {...common}>
        <rect x="3" y="5" width="18" height="14" rx="2.5" />
        <path d="m10 9 5 3-5 3z" />
      </svg>
    );
  }
  if (kind === "audio") {
    return (
      <svg {...common}>
        <path d="M9 18V6l10-2v12" />
        <circle cx="6.5" cy="18" r="2.5" />
        <circle cx="16.5" cy="16" r="2.5" />
      </svg>
    );
  }
  if (kind === "pdf" || kind === "doc" || kind === "sheet" || kind === "slide" || kind === "text") {
    return (
      <svg {...common}>
        <path d="M6 3h8l4 4v14H6z" />
        <path d="M14 3v4h4M9 12h6M9 16h6" />
      </svg>
    );
  }
  if (kind === "archive") {
    return (
      <svg {...common}>
        <path d="M4 7h16v13H4zM3 4h18v3H3z" />
        <path d="M10 11h4" />
      </svg>
    );
  }
  if (kind === "apk") {
    return (
      <svg {...common}>
        <rect x="5" y="3" width="14" height="18" rx="3" />
        <path d="M9 17h6M9 7h6" />
        <circle cx="12" cy="12" r="2" />
      </svg>
    );
  }
  if (kind === "code") {
    return (
      <svg {...common}>
        <path d="m8 8-4 4 4 4M16 8l4 4-4 4M13 5l-2 14" />
      </svg>
    );
  }
  return (
    <svg {...common}>
      <path d="M6 3h8l4 4v14H6z" />
      <path d="M14 3v4h4" />
    </svg>
  );
}

export function FileGlyph({
  kind,
  size = 22,
  label,
}: {
  kind: FileKind;
  size?: number;
  label?: string;
}) {
  const tone = TONES[kind];
  const showLabel = label && size >= 34;
  return (
    <span
      className="grid shrink-0 place-items-center rounded-xl border"
      style={{
        width: size,
        height: size,
        color: tone.text,
        background: tone.bg,
        borderColor: tone.border,
      }}
      aria-hidden="true"
    >
      {showLabel ? (
        <span className="text-[9px] font-bold tracking-wide">{label}</span>
      ) : (
        <Glyph kind={kind} size={Math.round(size * 0.5)} />
      )}
    </span>
  );
}

export function FileThumb({
  entry,
  size = 52,
  rounded = "rounded-xl",
  fill = false,
}: {
  entry: { kind: FileKind; thumb?: string; path: string; name: string };
  size?: number;
  rounded?: string;
  fill?: boolean;
}) {
  const fileUrl = useAppStore((state) => state.fileUrl);
  const [failed, setFailed] = useState(false);
  const src = entry.thumb ?? fileUrl(entry.path);
  const isVideo = entry.kind === "video";
  const showImage =
    !failed && src && (entry.kind === "image" || isVideo);

  if (!showImage) {
    return (
      <FileGlyph
        kind={entry.kind}
        size={size}
        label={entry.kind === "other" ? extensionLabel(entry.name) : undefined}
      />
    );
  }

  return (
    <span
      className={`relative block shrink-0 overflow-hidden border border-line/70 bg-surface-2 ${rounded} ${
        fill ? "size-full" : ""
      }`}
      style={fill ? undefined : { width: size, height: size }}
    >
      {isVideo ? (
        // `#t=0.1` asks the decoder for a frame a fraction into the clip, so
        // the tile shows a real poster instead of a black rectangle. No
        // controls: tapping the tile opens the full preview.
        <video
          src={`${src}#t=0.1`}
          muted
          playsInline
          preload="metadata"
          draggable={false}
          onError={() => setFailed(true)}
          className="size-full object-cover"
        />
      ) : (
        <img
          src={src}
          alt=""
          loading="lazy"
          draggable={false}
          onError={() => setFailed(true)}
          className="size-full object-cover"
        />
      )}
      {isVideo ? (
        <span className="absolute inset-0 grid place-items-center bg-black/20 text-white">
          <span className="grid size-6 place-items-center rounded-full bg-black/55">
            <svg width="10" height="10" viewBox="0 0 10 10" fill="currentColor">
              <path d="M2 1.5 8 5 2 8.5z" />
            </svg>
          </span>
        </span>
      ) : null}
      {entry.kind === "audio" ? (
        <span className="absolute right-0.5 bottom-0.5 grid size-4 place-items-center rounded-full bg-black/55 text-white">
          <svg width="8" height="8" viewBox="0 0 24 24" fill="currentColor">
            <path d="M9 18V6l10-2v12h-2V8.5l-6 1.2V18a3 3 0 1 1-2-2.8z" />
          </svg>
        </span>
      ) : null}
    </span>
  );
}
