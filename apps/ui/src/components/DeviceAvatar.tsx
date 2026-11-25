import { cx } from "./ui";
import { DeviceIcon } from "./Icons";
import type { Device } from "../types";
import { initials } from "../lib/format";

const gradients: Record<string, string> = {
  mobile: "from-primary/25 to-accent/10 text-primary",
  desktop: "from-accent/25 to-primary/5 text-accent",
  headless: "from-warning/20 to-danger/5 text-warning",
  server: "from-success/20 to-primary/5 text-success",
  web: "from-primary/20 to-success/10 text-primary",
};

export function DeviceAvatar({
  device,
  size = "md",
  showBadge = true,
}: {
  device: Device;
  size?: "sm" | "md" | "lg";
  showBadge?: boolean;
}) {
  const sizes = {
    sm: "size-9 rounded-xl text-xs",
    md: "size-12 rounded-2xl text-sm",
    lg: "size-16 rounded-3xl text-lg",
  } as const;
  return (
    <div className="relative shrink-0">
      <div
        className={cx(
          "grid place-items-center border border-line bg-linear-to-br font-semibold",
          gradients[device.type] ?? gradients.desktop,
          sizes[size],
        )}
        aria-hidden="true"
      >
        <span className="absolute opacity-15">
          <DeviceIcon type={device.type} size={size === "lg" ? 46 : 30} />
        </span>
        <span className="relative">{initials(device.alias)}</span>
      </div>
      {showBadge ? (
        <span
          className={cx(
            "absolute -right-0.5 -bottom-0.5 size-3 rounded-full border-2 border-surface",
            device.fast ? "bg-success" : "bg-muted",
          )}
          title={device.fast ? "Fling fast mode" : "Standard mode"}
        />
      ) : null}
    </div>
  );
}
