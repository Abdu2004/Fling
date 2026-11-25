import { describe, expect, it } from "vitest";
import {
  humanBytes,
  humanDuration,
  humanSpeed,
  initials,
  percent,
  shortFingerprint,
  timeAgo,
} from "./format";

describe("format helpers", () => {
  it("formats bytes at unit boundaries", () => {
    expect(humanBytes(0)).toBe("0 B");
    expect(humanBytes(1023)).toBe("1023 B");
    expect(humanBytes(1024)).toBe("1.0 KB");
    expect(humanBytes(5 * 1024 * 1024)).toBe("5.0 MB");
    expect(humanBytes(120 * 1024 * 1024)).toBe("120 MB");
  });

  it("formats speed and duration", () => {
    expect(humanSpeed(0)).toBe("—");
    expect(humanSpeed(2 * 1024 * 1024)).toBe("2.0 MB/s");
    expect(humanDuration(0)).toBe("0s");
    expect(humanDuration(45)).toBe("45s");
    expect(humanDuration(125)).toBe("2m 5s");
    expect(humanDuration(3_725)).toBe("1h 2m");
  });

  it("clamps percentages", () => {
    expect(percent(5, 10)).toBe(50);
    expect(percent(0, 0)).toBe(0);
    expect(percent(20, 10)).toBe(100);
    expect(percent(-1, 10)).toBe(0);
  });

  it("describes timestamps relative to now", () => {
    const now = 1_700_000_000_000;
    expect(timeAgo(now - 10_000, now)).toBe("just now");
    expect(timeAgo(now - 5 * 60_000, now)).toBe("5m ago");
    expect(timeAgo(now - 3 * 3_600_000, now)).toBe("3h ago");
    expect(timeAgo(now - 26 * 3_600_000, now)).toBe("yesterday");
  });

  it("derives initials and short fingerprints", () => {
    expect(initials("Pixel 9 Pro")).toBe("P9");
    expect(initials("Studio")).toBe("ST");
    expect(initials("  ")).toBe("?");
    expect(shortFingerprint("a".repeat(64))).toBe("aaaaaa…aaaa");
    expect(shortFingerprint("abc")).toBe("abc");
  });
});
