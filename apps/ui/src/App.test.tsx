import { describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

// Replace the demo bridge with an instant one so the app boots without timers.
vi.mock("./bridge", async (importOriginal) => {
  const actual = await importOriginal<typeof import("./bridge")>();
  class InstantBridge extends actual.MockBridge {
    constructor() {
      super({ instant: true, demo: false });
    }
  }
  return {
    ...actual,
    MockBridge: InstantBridge,
    createBridge: () => new InstantBridge(),
  };
});

import App from "./App";

function navButton(name: string): HTMLElement {
  const nav = screen.getAllByRole("navigation", { name: "Main" })[0]!;
  return within(nav).getByRole("button", { name });
}

describe("Fling UI", () => {
  it("walks the primary send, receive, history and settings flows", async () => {
    const user = userEvent.setup();
    render(<App />);

    // Boot on Home with discovered devices and seeded history.
    expect(
      await screen.findByRole("heading", { name: /ready to fling/i }),
    ).toBeInTheDocument();
    expect(screen.getAllByText("Pixel 9 Pro").length).toBeGreaterThan(0);

    // Send: pick a device, open the file sheet.
    await user.click(navButton("Send"));
    expect(
      screen.getByRole("heading", { name: "Send files" }),
    ).toBeInTheDocument();
    await user.click(screen.getAllByRole("button", { name: /Studio PC/ })[0]!);
    expect(
      screen.getByRole("dialog", { name: /Send to Studio PC/i }),
    ).toBeInTheDocument();
    expect(screen.getByText(/Choose files first/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "System picker" }));
    expect(screen.getByText("holiday-photo.jpg")).toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: /Send 2 files/ }),
    );
    expect(
      await screen.findByRole("heading", { name: "Transfers" }),
    ).toBeInTheDocument();

    // Receive: start the hotspot flow and show the QR code.
    await user.click(navButton("Receive"));
    await user.click(screen.getByRole("button", { name: /Start receiving/ }));
    expect(await screen.findByText("Scan with Fling")).toBeInTheDocument();
    expect(screen.getByText("Fling-SwiftFalcon")).toBeInTheDocument();
    expect(screen.getByText("Live")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /Stop receiving/ }));
    expect(
      screen.getByRole("button", { name: /Start receiving/ }),
    ).toBeInTheDocument();

    // History: seeded entries are visible and filterable.
    await user.click(navButton("History"));
    expect(screen.getByText("IMG_20261124_1832.jpg")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Received" }));
    expect(screen.getByText("IMG_20261124_1832.jpg")).toBeInTheDocument();
    expect(screen.queryByText("Q4-report.pdf")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Sent" }));
    expect(screen.getAllByText("Q4-report.pdf").length).toBeGreaterThan(0);

    // Sync: the folder picker fills the path, scanning targets the selected
    // peer, and starting a plan lands on the transfers screen.
    await user.click(navButton("Sync"));
    await user.click(screen.getByRole("button", { name: "Browse for folder" }));
    expect(screen.getByLabelText("Folder to sync")).toHaveValue(
      "~/Pictures/Fling Sync",
    );
    expect(screen.getByLabelText("Sync target")).not.toHaveValue("");
    await user.click(screen.getByRole("button", { name: "Scan folder" }));
    await user.click(
      await screen.findByRole("button", { name: /^Sync \d+ files?$/ }),
    );
    expect(
      await screen.findByRole("heading", { name: "Transfers" }),
    ).toBeInTheDocument();

    // Settings: rename the device, save, and land back home with the new name.
    await user.click(navButton("Settings"));
    const alias = screen.getByLabelText("Device name");
    await user.clear(alias);
    await user.type(alias, "Test Device");
    await user.click(screen.getByRole("button", { name: /Save settings/ }));
    expect(
      await screen.findByRole("heading", { name: /Test, ready to fling/i }),
    ).toBeInTheDocument();

    // Developer hook: an incoming request can be accepted from the modal.
    await user.click(navButton("Settings"));
    await user.click(screen.getByRole("button", { name: "Simulate" }));
    expect(
      screen.getByRole("dialog", { name: "Incoming files" }),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Accept" }));
    expect(
      await screen.findByRole("heading", { name: "Transfers" }),
    ).toBeInTheDocument();
    expect(screen.getAllByText(/Receiving/).length).toBeGreaterThan(0);
    expect(screen.getAllByText(/Complete/).length).toBeGreaterThan(0);
  });
});
