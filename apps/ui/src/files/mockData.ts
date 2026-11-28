import type { FsEntry, FsRoot, FileKind, PickerTab } from "./types";
import { kindForName } from "./browser";

const NOW = 1_765_000_000_000;
const DAY = 86_400_000;

export const MOCK_ROOTS: FsRoot[] = [
  { id: "internal", label: "Internal Storage", path: "internal", storage: "internal" },
  { id: "sd", label: "SD card", path: "sd", storage: "sd" },
  { id: "downloads", label: "Downloads", path: "internal/Downloads", storage: "quick" },
  { id: "dcim", label: "DCIM", path: "internal/DCIM", storage: "quick" },
  { id: "documents", label: "Documents", path: "internal/Documents", storage: "quick" },
  { id: "whatsapp", label: "WhatsApp", path: "internal/WhatsApp", storage: "quick" },
  { id: "screenshots", label: "Screenshots", path: "internal/DCIM/Screenshots", storage: "quick" },
];

function seedFor(text: string): number {
  let seed = 2166136261;
  for (let i = 0; i < text.length; i += 1) {
    seed ^= text.charCodeAt(i);
    seed = Math.imul(seed, 16777619);
  }
  return seed >>> 0;
}

function random(seed: number): () => number {
  let state = seed;
  return () => {
    state |= 0;
    state = (state + 0x6d2b79f5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const PALETTES = [
  ["#00d8f0", "#2e7cf6"],
  ["#f0b429", "#f0554d"],
  ["#31d0a0", "#00a6c8"],
  ["#a78bfa", "#2e7cf6"],
  ["#fb7185", "#f0b429"],
  ["#34d399", "#0ea5e9"],
];

function svgThumb(name: string, kind: FileKind): string {
  const rand = random(seedFor(name));
  const [a, b] = PALETTES[Math.floor(rand() * PALETTES.length)] ?? ["#00d8f0", "#2e7cf6"];
  const icon =
    kind === "video"
      ? `<path d="M180 88l70 44-70 44z" fill="white" fill-opacity=".92"/>`
      : kind === "audio"
        ? `<circle cx="215" cy="140" r="28" fill="none" stroke="white" stroke-width="9"/><path d="M243 140v-58l44-10v60" fill="none" stroke="white" stroke-width="9" stroke-linecap="round"/>`
        : `<circle cx="154" cy="110" r="26" fill="white" fill-opacity=".35"/><path d="M90 190l62-64 44 40 38-36 66 60z" fill="white" fill-opacity=".8"/>`;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="400" height="260"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient></defs><rect width="400" height="260" fill="url(#g)"/>${icon}<text x="24" y="238" font-family="sans-serif" font-size="22" fill="white" fill-opacity=".9">${escapeXml(name.slice(0, 32))}</text></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

function escapeXml(text: string): string {
  return text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

function entry(
  parent: string,
  name: string,
  size: number,
  ageDays: number,
  overrides: Partial<FsEntry> = {},
): FsEntry {
  const kind = overrides.kind ?? kindForName(name);
  const path = `${parent}/${name}`;
  return {
    id: path,
    name,
    path,
    kind,
    size,
    modified: NOW - ageDays * DAY,
    thumb: kind === "image" || kind === "video" || kind === "audio" ? svgThumb(name, kind) : undefined,
    previewText:
      kind === "text" || kind === "code"
        ? `${name}\n\nThis is a local preview. Fling never uploads or indexes file contents; this sample text stands in for the real document on your device.`
        : undefined,
    ...overrides,
  };
}

const folder = (parent: string, name: string, childCount: number, hidden = false): FsEntry =>
  entry(parent, name, 0, 2, { kind: "folder", childCount, hidden });

const PHOTO_NAMES = [
  "IMG_20261124_1832.jpg",
  "IMG_20261123_1410.jpg",
  "IMG_20261122_0955.jpg",
  "IMG_20261120_1744.jpg",
  "IMG_20261118_1201.jpg",
  "IMG_20261117_0830.jpg",
  "IMG_20261115_2010.jpg",
  "IMG_20261112_1548.jpg",
];

const SCREENSHOT_NAMES = [
  "Screenshot_20261125-090411.png",
  "Screenshot_20261124-221530.png",
  "Screenshot_20261123-181202.png",
  "Screenshot_20261122-104455.png",
  "Screenshot_20261120-235901.png",
  "Screenshot_20261118-074512.png",
];

const VIDEO_NAMES = [
  "VID_20261120_190244.mp4",
  "Trip to the coast.mp4",
  "Concert clip.mkv",
  "Screen recording 11-23.webm",
  "Birthday_2026.mov",
];

const AUDIO_NAMES = [
  "Midnight Drive.mp3",
  "Paper Planes.flac",
  "Sunday Morning.m4a",
  "Low Tide.wav",
  "Neon Rain.mp3",
  "Field Notes.ogg",
  "Half Light.mp3",
  "Afterglow.m4a",
];

const APK_NAMES = [
  "Fling-1.0.0.apk",
  "Camera Pro_4.2.1.apk",
  "Offline Maps.apk",
  "Podcast Player.apk",
];

const DOC_NAMES = [
  "Q4-report.pdf",
  "Project brief.docx",
  "Budget 2026.xlsx",
  "Launch deck.pptx",
  "Meeting notes.txt",
  "readme.md",
  "archive-2025.zip",
  "config.json",
];

function filesFrom(parent: string, names: string[], baseSize: number): FsEntry[] {
  return names.map((name, index) => {
    const rand = random(seedFor(`${parent}/${name}`));
    const kind = kindForName(name);
    const size =
      kind === "image"
        ? Math.round((1.8 + rand() * 4) * 1_000_000)
        : kind === "video"
          ? Math.round((18 + rand() * 220) * 1_000_000)
          : kind === "audio"
            ? Math.round((3 + rand() * 8) * 1_000_000)
            : Math.round(baseSize * (0.5 + rand()));
    return entry(parent, name, size, index + rand() * 12, {
      durationSecs:
        kind === "video"
          ? Math.round(20 + rand() * 180)
          : kind === "audio"
            ? Math.round(120 + rand() * 220)
            : undefined,
    });
  });
}

let downloadsCache: FsEntry[] | null = null;

/** 10,000 deterministic files, generated once and reused. */
export function mockDownloadEntries(): FsEntry[] {
  if (downloadsCache) return downloadsCache;
  const rand = random(seedFor("downloads-10k"));
  const generated: FsEntry[] = [];
  for (let index = 0; index < 10_000; index += 1) {
    const kindRoll = rand();
    const name =
      kindRoll > 0.72
        ? `Report ${String(index + 1).padStart(5, "0")}.pdf`
        : kindRoll > 0.58
          ? `Clip ${String(index + 1).padStart(5, "0")}.mp4`
          : kindRoll > 0.44
            ? `Photo ${String(index + 1).padStart(5, "0")}.jpg`
            : kindRoll > 0.32
              ? `Bundle ${String(index + 1).padStart(5, "0")}.zip`
              : kindRoll > 0.2
                ? `Track ${String(index + 1).padStart(5, "0")}.mp3`
                : kindRoll > 0.08
                  ? `Notes ${String(index + 1).padStart(5, "0")}.txt`
                  : `build-${String(index + 1).padStart(5, "0")}.json`;
    const kind = kindForName(name);
    generated.push(
      entry("internal/Downloads", name, Math.round(900 + rand() * 90_000_000), rand() * 400, {
        kind,
        thumb:
          kind === "image" || kind === "video" || kind === "audio"
            ? svgThumb(name, kind)
            : undefined,
        previewText: kind === "text" || kind === "code" ? `${name}\n\nPreview generated locally.` : undefined,
      }),
    );
  }
  downloadsCache = [...generated, ...DOWNLOAD_EXTRAS];
  return downloadsCache;
}

const DOWNLOAD_EXTRAS = filesFrom("internal/Downloads", DOC_NAMES, 4_000_000);

const TREE: Record<string, FsEntry[]> = {
  internal: [
    folder("internal", "DCIM", 2),
    folder("internal", "Downloads", 10_008),
    folder("internal", "Documents", 12),
    folder("internal", "Pictures", 2),
    folder("internal", "Music", 8),
    folder("internal", "Movies", 5),
    folder("internal", "WhatsApp", 3),
    folder("internal", "Android", 2),
    entry("internal", ".fling-cache", 1_200_000, 1, { kind: "folder", hidden: true }),
  ],
  "internal/DCIM": [folder("internal/DCIM", "Camera", PHOTO_NAMES.length), folder("internal/DCIM", "Screenshots", SCREENSHOT_NAMES.length)],
  "internal/DCIM/Camera": filesFrom("internal/DCIM/Camera", PHOTO_NAMES, 3_000_000),
  "internal/DCIM/Screenshots": filesFrom("internal/DCIM/Screenshots", SCREENSHOT_NAMES, 700_000),
  "internal/Downloads": [],
  "internal/Documents": [
    ...filesFrom("internal/Documents", DOC_NAMES, 4_000_000),
    folder("internal/Documents", "Invoices", 4),
    folder("internal/Documents", "Work", 8),
  ],
  "internal/Documents/Invoices": filesFrom("internal/Documents/Invoices", [
    "invoice-001.pdf",
    "invoice-002.pdf",
    "invoice-003.pdf",
    "invoice-004.pdf",
  ], 300_000),
  "internal/Documents/Work": filesFrom("internal/Documents/Work", [
    "roadmap.md",
    "design-notes.txt",
    "contract.pdf",
    "team.json",
    "release-plan.docx",
  ], 900_000),
  "internal/Pictures": [folder("internal/Pictures", "Fling Sync", 6), ...filesFrom("internal/Pictures", ["wallpaper-dark.png", "wallpaper-light.png"], 2_000_000)],
  "internal/Pictures/Fling Sync": filesFrom("internal/Pictures/Fling Sync", [
    "holiday-photo.jpg",
    "sunset.jpg",
    "harbour.jpg",
    "poster.png",
    "receipt.jpg",
    "screenshot.png",
  ], 2_000_000),
  "internal/Music": filesFrom("internal/Music", AUDIO_NAMES, 5_000_000),
  "internal/Movies": filesFrom("internal/Movies", VIDEO_NAMES, 80_000_000),
  "internal/WhatsApp": [
    folder("internal/WhatsApp", "Media", 3),
    entry("internal/WhatsApp", "chat-export.txt", 45_000, 9, { kind: "text", previewText: "WhatsApp chat export\n\n[10:42] Alex: Sending the photos now." }),
  ],
  "internal/WhatsApp/Media": [
    folder("internal/WhatsApp/Media", "Images", 3),
    folder("internal/WhatsApp/Media", "Video", 2),
    folder("internal/WhatsApp/Media", "Audio", 2),
  ],
  "internal/WhatsApp/Media/Images": filesFrom("internal/WhatsApp/Media/Images", ["WA_0001.jpg", "WA_0002.jpg", "WA_0003.jpg"], 1_200_000),
  "internal/WhatsApp/Media/Video": filesFrom("internal/WhatsApp/Media/Video", ["WA_0101.mp4", "WA_0102.mp4"], 12_000_000),
  "internal/WhatsApp/Media/Audio": filesFrom("internal/WhatsApp/Media/Audio", ["PTT-20261120.opus", "PTT-20261121.opus"], 300_000).map((item) => ({ ...item, kind: "audio" as const })),
  "internal/Android": [
    folder("internal/Android", "data", 0),
    folder("internal/Android", "media", 0),
  ],
  "internal/Android/data": [],
  "internal/Android/media": [],
  "internal/.fling-cache": filesFrom("internal/.fling-cache", ["thumbnail-1.jpg", "thumbnail-2.jpg"], 220_000),
  sd: [
    folder("sd", "Backups", 4),
    folder("sd", "Movies", 3),
    folder("sd", "Music", 3),
    folder("sd", "Photos", 4),
  ],
  "sd/Backups": filesFrom("sd/Backups", ["fling-backup-2026-11.zip", "fling-backup-2026-10.zip", "contacts.vcf", "notes.txt"], 8_000_000),
  "sd/Movies": filesFrom("sd/Movies", ["Family holiday.mp4", "Drone footage.mov", "Wedding clip.mp4"], 300_000_000),
  "sd/Music": filesFrom("sd/Music", ["Roadtrip playlist.mp3", "Live session.flac", "Voice memo.m4a"], 8_000_000),
  "sd/Photos": filesFrom("sd/Photos", ["DSC_0011.jpg", "DSC_0012.jpg", "DSC_0013.jpg", "DSC_0014.jpg"], 4_000_000),
};

const APPS = filesFrom("internal/Downloads", APK_NAMES, 30_000_000).map((item) => ({
  ...item,
  kind: "apk" as const,
}));

export function mockEntries(path: string): FsEntry[] {
  if (path === "internal/Downloads") return mockDownloadEntries();
  return TREE[path] ?? [];
}

export function mockMedia(tab: Exclude<PickerTab, "files">): FsEntry[] {
  const all = [
    ...mockEntries("internal/DCIM/Camera"),
    ...mockEntries("internal/DCIM/Screenshots"),
    ...mockEntries("internal/Pictures/Fling Sync"),
    ...mockEntries("internal/WhatsApp/Media/Images"),
    ...mockEntries("internal/Movies"),
    ...mockEntries("internal/WhatsApp/Media/Video"),
    ...mockEntries("internal/Music"),
    ...mockEntries("internal/WhatsApp/Media/Audio"),
    ...mockEntries("sd/Photos"),
    ...mockEntries("sd/Movies"),
    ...mockEntries("sd/Music"),
    ...APPS,
  ];
  switch (tab) {
    case "apps":
      return APPS;
    case "photos":
      return all.filter((item) => item.kind === "image");
    case "videos":
      return all.filter((item) => item.kind === "video");
    case "music":
      return all.filter((item) => item.kind === "audio");
  }
}

export function findMockEntry(path: string): FsEntry | null {
  const parent = path.slice(0, path.lastIndexOf("/"));
  return mockEntries(parent).find((item) => item.path === path) ?? null;
}
